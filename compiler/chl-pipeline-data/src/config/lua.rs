mod graph;
mod library;
mod package;
mod profile;
mod state;
mod target;
mod values;

use std::cell::Cell;
use std::path::Path;

use mlua::chunk::ChunkMode;
use mlua::{
    Error, FromLuaMulti, HookTriggers, IntoLuaMulti, Lua, LuaOptions, Result, StdLib, Table,
    Value, VmState,
};

use self::state::{DepPrefix, FfiIncludeDraft, Shared, State};
use self::values::{error_message, fail};
use crate::config::schema::{
    Core, FfiInclude, Mount, PackageConfig, ProfileConfig, ProjectConfig, TargetConfig, TargetKind,
};

const MEMORY_LIMIT: usize = 64 * 1024 * 1024;
const HOOK_INTERVAL: u32 = 10_000;
const INSTRUCTION_BUDGET: u32 = 1_000;

pub(super) fn evaluate(file: &Path, core: Option<Core>) -> std::result::Result<ProjectConfig, String> {
    let file = file
        .canonicalize()
        .map_err(|error| format!("cannot read '{}': {error}", file.display()))?;
    let state = Shared::default();
    let run = || -> Result<graph::Graph> {
        let lua = sandbox()?;
        package::register(&lua, &state)?;
        library::register(&lua, &state)?;
        profile::register(&lua, &state)?;
        target::register(&lua, &state)?;
        state.borrow_mut().intern(file);
        if let Some(core) = core {
            let original = package::from_path(&state, Core::Hosted.path())?;
            let selected = package::from_path(&state, core.path())?;
            state.borrow_mut().core_override = Some((original, selected));
        }
        graph::resolve(&lua, &state)
    };
    let graph = run().map_err(|error| error_message(&error))?;

    assemble(state.take(), graph)
}

fn sandbox() -> Result<Lua> {
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(MEMORY_LIMIT)?;

    let globals = lua.globals();
    for name in ["dofile", "loadfile", "load", "require", "collectgarbage", "print"] {
        globals.raw_set(name, Value::Nil)?;
    }
    let math: Table = globals.get("math")?;
    math.raw_set("random", Value::Nil)?;
    math.raw_set("randomseed", Value::Nil)?;
    let string: Table = globals.get("string")?;
    string.raw_set("dump", Value::Nil)?;

    let budget = Cell::new(0u32);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_INTERVAL),
        move |_, debug| {
            budget.set(budget.get() + 1);
            if budget.get() <= INSTRUCTION_BUDGET {
                return Ok(VmState::Continue);
            }
            let source = debug.source().short_src.map(|source| source.into_owned());
            let location = source
                .zip(debug.current_line())
                .map(|(source, line)| format!("{source}:{line}: "))
                .unwrap_or_default();
            Err(Error::runtime(format!(
                "{location}configuration exceeded its instruction budget"
            )))
        },
    )?;
    Ok(lua)
}

fn global<A, R>(
    lua: &Lua,
    state: &Shared,
    name: &str,
    function: impl Fn(&Lua, &Shared, A) -> Result<R> + 'static,
) -> Result<()>
where
    A: FromLuaMulti,
    R: IntoLuaMulti,
{
    let state = state.clone();
    lua.globals().raw_set(
        name,
        lua.create_function(move |lua, arguments: A| function(lua, &state, arguments))?,
    )
}

fn run_file(lua: &Lua, path: &Path) -> Result<Value> {
    let name = path.display().to_string();
    let source = std::fs::read_to_string(path)
        .map_err(|error| fail(lua, format!("cannot read '{name}': {error}")))?;

    let environment = lua.create_table()?;
    let metatable = lua.create_table()?;
    metatable.raw_set("__index", lua.globals())?;
    environment.set_metatable(Some(metatable))?;

    lua.load(source)
        .set_name(format!("@{name}"))
        .set_mode(ChunkMode::Text)
        .set_environment(environment)
        .eval::<Value>()
}

fn assemble(mut state: State, graph: graph::Graph) -> std::result::Result<ProjectConfig, String> {
    let packages = assemble_packages(&state, &graph)?;
    let root = &state.packages[0];
    let mut profiles: Vec<ProfileConfig> = Vec::new();
    for draft in &root.profiles {
        let settings = match draft.base {
            Some(base) => draft.settings.clone().inherit(&profiles[base].settings),
            None => draft.settings.clone(),
        };
        profiles.push(ProfileConfig { name: draft.name.clone(), settings });
    }
    let targets = assemble_targets(&mut state.targets, &packages, &graph)?;
    Ok(ProjectConfig {
        root: packages[0].root.clone(),
        intrinsic: graph.intrinsic,
        packages,
        profiles,
        targets,
    })
}

fn assemble_packages(state: &State, graph: &graph::Graph) -> std::result::Result<Vec<PackageConfig>, String> {
    let mut packages: Vec<PackageConfig> = Vec::new();
    for &index in &graph.packages {
        let draft = &state.packages[index];
        let name = draft.name.clone().expect("packages declare their name before assembly");
        let own_prefix = draft.prefix.clone().unwrap_or_else(|| name.clone());
        let root = draft.script.parent().unwrap_or(Path::new("")).to_path_buf();
        if let Some(other) = packages.iter().find(|package| package.name == name) {
            return Err(format!(
                "package name '{name}' is declared by both '{}' and '{}'",
                other.root.display(), root.display()
            ));
        }
        let source_root = draft.source_root.clone().unwrap_or_else(|| root.clone());
        let mut deps = Vec::new();
        let mut mounts: Vec<Mount> = Vec::new();
        for dep in &draft.deps {
            let target = graph.index(dep.package);
            let selected = graph.packages[target];
            if selected == index {
                return Err(format!(
                    "package '{name}' cannot depend on itself; use package(name, prefix) to set its import prefix"
                ));
            }
            let provider = &state.packages[selected];
            if provider.library.is_none() {
                return Err(format!("{} declares no library() to depend on", provider.label()));
            }
            if !deps.contains(&target) {
                deps.push(target);
            }
            let prefix = match &dep.prefix {
                DepPrefix::Unmounted => continue,
                DepPrefix::Explicit(prefix) => prefix.clone(),
                DepPrefix::Default => {
                    let declared = &state.packages[dep.package];
                    let declared_name = declared
                        .name
                        .as_ref()
                        .expect("declared dependencies declare their name before assembly");
                    declared.prefix.clone().unwrap_or_else(|| declared_name.clone())
                }
            };
            if prefix == own_prefix {
                return Err(format!(
                    "package '{name}' mounts '{prefix}', which clashes with its own import prefix"
                ));
            }
            if mounts.iter().any(|existing| existing.prefix == prefix) {
                return Err(format!(
                    "package '{name}' mounts module prefix '{prefix}' more than once"
                ));
            }
            mounts.push(Mount { prefix, target });
        }
        packages.push(PackageConfig {
            name,
            prefix: own_prefix,
            root,
            source_root,
            mounts,
            deps,
            library: draft.library.clone(),
            includes: draft.includes.clone(),
            defines: draft.defines.clone(),
            objects: draft.objects.clone(),
            links: draft.links.clone(),
            flags: draft.flags.clone(),
        });
    }

    Ok(packages)
}

fn assemble_targets(
    drafts: &mut Vec<state::TargetDraft>,
    packages: &[PackageConfig],
    graph: &graph::Graph,
) -> std::result::Result<Vec<TargetConfig>, String> {
    drafts.retain_mut(|target| {
        let Some(index) = graph.selected(target.package) else {
            return false;
        };
        target.package = index;
        for include in &mut target.ffi_includes {
            include.package = graph.index(include.package);
        }
        true
    });
    let mut targets = Vec::new();
    for (index, draft) in drafts.iter().enumerate() {
        let empty = match draft.kind {
            TargetKind::Executable => draft.matches.is_empty(),
            TargetKind::FfiLib => draft.matches.is_empty() && draft.headers.is_empty(),
        };
        if empty {
            return Err(format!("target '{}' has no match patterns", draft.name));
        }
        let ffi_includes = draft
            .ffi_includes
            .iter()
            .map(|include| ffi_include(drafts, packages, index, include))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        targets.push(TargetConfig {
            name: draft.name.clone(),
            kind: draft.kind,
            package: draft.package,
            matches: draft.matches.clone(),
            excludes: draft.excludes.clone(),
            headers: draft.headers.clone(),
            ffi_includes,
            flags: draft.flags.clone(),
        });
    }
    for target in 0..targets.len() {
        ffi_cycle(&targets, target, &mut Vec::new())?;
    }

    Ok(targets)
}

fn ffi_include(
    targets: &[state::TargetDraft],
    packages: &[PackageConfig],
    target: usize,
    include: &FfiIncludeDraft,
) -> std::result::Result<FfiInclude, String> {
    let label = format!("package '{}'", packages[include.package].name);
    let found = targets
        .iter()
        .position(|other| other.package == include.package && other.name == include.name);
    let Some(index) = found else {
        return Err(format!("{label} declares no target '{}'", include.name));
    };
    if targets[index].kind != TargetKind::FfiLib {
        return Err(format!("target '{}' of {label} is not an ffi-lib", include.name));
    }
    if index == target {
        return Err(format!("ffi-lib '{}' cannot include its own headers", include.name));
    }
    Ok(FfiInclude { target: index, prefix: include.prefix.clone() })
}

fn ffi_cycle(targets: &[TargetConfig], target: usize, path: &mut Vec<usize>) -> std::result::Result<(), String> {
    if path.contains(&target) {
        return Err(format!("ffi_lib_c_include cycle through target '{}'", targets[target].name));
    }
    path.push(target);
    for include in &targets[target].ffi_includes {
        ffi_cycle(targets, include.target, path)?;
    }
    path.pop();
    Ok(())
}
