use std::path::{Component, Path, PathBuf};

use chl_namespace::chl_library_directory;
use mlua::{Lua, Result, Value, Variadic};

use crate::config::CONFIG_FILE;
use crate::config::lua::global;
use crate::config::lua::state::{DepPrefix, Dependency, Shared};
use crate::config::lua::values::{define, fail, identifier, links, string};
use crate::config::schema::{Core, IncludeSpec, IncludeSpecSource};

const GLOB_CHARACTERS: &[char] = &['*', '?', '['];

pub(super) fn register(lua: &Lua, state: &Shared) -> Result<()> {
    global(lua, state, "package", |lua, state, (name, prefix): (Value, Value)| {
        declare_package(lua, state, &name, &prefix)
    })?;
    global(lua, state, "source_root", |lua, state, path: Value| {
        let path = state.borrow().directory().join(string(lua, &path, "source_root")?);
        let mut state = state.borrow_mut();
        let package = state.package();
        if package.source_root.is_some() {
            return Err(fail(lua, "source_root is declared more than once"));
        }
        package.source_root = Some(path);
        Ok(())
    })?;
    global(lua, state, "include", |lua, state, (source, prefix): (Value, Value)| {
        include(lua, state, &source, &prefix)
    })?;
    global(lua, state, "define", |lua, state, (name, value): (Value, Value)| {
        if let Some(definition) = define(lua, &name, &value)? {
            state.borrow_mut().package().defines.push(definition);
        }
        Ok(())
    })?;
    global(lua, state, "link", |lua, state, values: Variadic<Value>| {
        let mut entries = Vec::new();
        for value in values {
            entries.extend(links(lua, value)?);
        }
        state.borrow_mut().package().links.extend(entries);
        Ok(())
    })?;
    global(lua, state, "object", |lua, state, values: Variadic<Value>| {
        let directory = state.borrow().directory();
        let mut paths = Vec::new();
        for value in values {
            paths.push(directory.join(string(lua, &value, "object")?));
        }
        state.borrow_mut().package().objects.extend(paths);
        Ok(())
    })?;
    global(lua, state, "builtin", |lua, _, name: Value| {
        let name = string(lua, &name, "builtin")?;
        if name.is_empty() || Path::new(&name).components().any(|part| !matches!(part, Component::Normal(_))) {
            return Err(fail(lua, "builtin expects a relative library path"));
        }
        Ok(chl_library_directory(&name))
    })?;
    global(lua, state, "hosted", |_, _, ()| Ok(Core::Hosted.path()))?;
    global(lua, state, "bare", |_, _, ()| Ok(Core::Bare.path()))?;
    global(lua, state, "dep", |lua, state, (path, prefix, replacement): (Value, Value, Value)| {
        let package = resolve(lua, state, &path, "dep")?;
        dep(lua, state, package, prefix, replacement)
    })?;
    global(lua, state, "stdlib", |lua, state, (prefix, extra): (Value, Value)| {
        if !extra.is_nil() {
            return Err(fail(lua, "stdlib accepts only a prefix, use core(prefix, override) to depend on core"));
        }
        let package = builtin(state, "std")?;
        dep(lua, state, package, prefix, Value::Nil)
    })?;
    global(lua, state, "core", |lua, state, (prefix, replacement): (Value, Value)| {
        let package = from_path(state, Core::Hosted.path())?;
        dep(lua, state, package, prefix, replacement)
    })?;
    global(lua, state, "flags", |lua, state, values: Variadic<Value>| {
        let mut parsed = Vec::with_capacity(values.len());
        for value in values {
            parsed.push(string(lua, &value, "flags")?);
        }
        let mut state = state.borrow_mut();
        let flags = &mut state.package().flags;
        for flag in parsed {
            flags.apply(&flag).map_err(|msg| fail(lua, msg))?;
        }
        Ok(())
    })?;
    Ok(())
}

pub(super) fn builtin(state: &Shared, name: &str) -> Result<usize> {
    from_path(state, PathBuf::from(chl_library_directory(name)))
}

pub(super) fn from_path(state: &Shared, path: PathBuf) -> Result<usize> {
    let path = if path.is_dir() { path.join(CONFIG_FILE) } else { path };
    let script = path.canonicalize().map_err(|error| {
        mlua::Error::runtime(format!("cannot resolve package '{}': {error}", path.display()))
    })?;
    Ok(state.borrow_mut().intern(script))
}

pub(super) fn resolve(lua: &Lua, state: &Shared, path: &Value, what: &str) -> Result<usize> {
    let path = state.borrow().directory().join(string(lua, path, what)?);
    from_path(state, path).map_err(|error| fail(lua, error))
}

fn declare_package(lua: &Lua, state: &Shared, name: &Value, prefix: &Value) -> Result<()> {
    let name = package_ident(lua, name, "package name")?;
    let prefix = match prefix {
        Value::Nil => None,
        other => Some(package_ident(lua, other, "package prefix")?),
    };
    let mut state = state.borrow_mut();
    let package = state.package();
    if package.name.is_some() {
        return Err(fail(lua, "package is declared more than once"));
    }
    package.name = Some(name);
    package.prefix = prefix;
    Ok(())
}

fn package_ident(lua: &Lua, value: &Value, what: &str) -> Result<String> {
    let name = identifier(lua, value, what)?;
    if name == "_" {
        return Err(fail(lua, format!("{what} cannot be '_'")));
    }
    Ok(name)
}

fn dep(lua: &Lua, state: &Shared, package: usize, prefix: Value, replacement: Value) -> Result<()> {
    let prefix = match prefix {
        Value::Nil => DepPrefix::Default,
        value => {
            let ident = identifier(lua, &value, "module prefix")?;
            if ident == "_" {
                DepPrefix::Unmounted
            } else {
                DepPrefix::Explicit(ident)
            }
        }
    };
    let current = state.borrow().current;
    if package == current {
        return Err(fail(
            lua,
            "a package cannot depend on itself; use package(name, prefix) to set its import prefix",
        ));
    }
    let forced = state.borrow().core_override;
    let replacement = match (forced, replacement) {
        (Some((from, to)), _) if package == from => Some(to),
        (_, Value::Nil) => None,
        (_, path) => Some(resolve(lua, state, &path, "dependency replacement")?),
    };
    if replacement == Some(current) {
        return Err(fail(
            lua,
            "a package cannot depend on itself; use package(name, prefix) to set its import prefix",
        ));
    }
    let mut state = state.borrow_mut();
    let draft = state.package();
    if let DepPrefix::Explicit(prefix) = &prefix
        && draft.deps.iter().any(|dep| matches!(&dep.prefix, DepPrefix::Explicit(existing) if existing == prefix))
    {
        return Err(fail(lua, format!("module prefix '{prefix}' is mounted more than once")));
    }
    draft.deps.push(Dependency { package, prefix, replacement });
    Ok(())
}

pub(super) fn prefix(lua: &Lua, value: &Value) -> Result<Option<String>> {
    match value {
        Value::Nil => Ok(None),
        other => Ok(Some(string(lua, other, "include prefix")?.trim_matches('/').to_string())
            .filter(|alias| !alias.is_empty())),
    }
}

fn include(lua: &Lua, state: &Shared, source: &Value, alias: &Value) -> Result<()> {
    let alias = prefix(lua, alias)?;
    let path = string(lua, source, "include")?;
    let directory = state.borrow().directory();
    let source = match path.contains(GLOB_CHARACTERS) {
        true => IncludeSpecSource::Glob { base: directory, pattern: path },
        false => IncludeSpecSource::Directory(directory.join(path)),
    };
    state.borrow_mut().package().includes.push(IncludeSpec { source, alias });
    Ok(())
}
