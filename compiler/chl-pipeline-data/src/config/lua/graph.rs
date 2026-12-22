use mlua::{Error, Lua, Result};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::config::lua::package;
use crate::config::lua::run_file;
use crate::config::lua::state::{DepPrefix, Shared, State};
use crate::config::lua::values::error_message;

pub(super) struct Graph {
    pub packages: Vec<usize>,
    pub intrinsic: usize,
    indices: FxHashMap<usize, usize>,
}

pub(super) fn resolve(lua: &Lua, state: &Shared) -> Result<Graph> {
    let intrinsic = package::builtin(state, "intrinsic")?;
    let mut active = Graph::new(intrinsic).packages;
    let mut loaded = FxHashSet::default();
    let mut failures = FxHashMap::default();
    let mut seen = FxHashSet::default();
    loop {
        if !seen.insert(active.clone()) {
            return Err(Error::runtime(
                "dependency substitutions change their own declarations",
            ));
        }
        for &index in &active {
            if loaded.insert(index) {
                state.borrow_mut().current = index;
                let file = state.borrow().packages[index].script.clone();
                if let Err(error) = run_file(lua, &file) {
                    failures.insert(index, error_message(&error));
                }
            }
        }

        let borrowed = state.borrow();
        let mut redirects = Substitutions::collect(&borrowed, &active, intrinsic);
        let mut graph = Graph::new(intrinsic);
        graph.discover(&borrowed, &mut redirects);
        if graph.packages != active {
            active = graph.packages;
            continue;
        }
        for index in active.iter().copied() {
            if let Some(message) = failures.remove(&index) {
                return Err(Error::runtime(message));
            }
            let draft = &borrowed.packages[index];
            if draft.name.is_none() {
                return Err(Error::runtime(format!(
                    "'{}' does not declare its package with package(\"name\")",
                    draft.script.display()
                )));
            }
        }
        if let Some(message) = redirects.error {
            return Err(Error::runtime(message));
        }
        let default_declared = active
            .iter()
            .flat_map(|&index| borrowed.packages[index].deps.iter())
            .filter(|dep| dep.prefix == DepPrefix::Default)
            .map(|dep| dep.package)
            .filter(|package| !active.contains(package))
            .collect::<Vec<_>>();
        drop(borrowed);
        for index in default_declared {
            if loaded.insert(index) {
                state.borrow_mut().current = index;
                let file = state.borrow().packages[index].script.clone();
                if let Err(error) = run_file(lua, &file) {
                    failures.insert(index, error_message(&error));
                }
            }
            if let Some(message) = failures.remove(&index) {
                return Err(Error::runtime(message));
            }
            let borrowed = state.borrow();
            let draft = &borrowed.packages[index];
            if draft.name.is_none() {
                return Err(Error::runtime(format!(
                    "'{}' does not declare its package with package(\"name\")",
                    draft.script.display()
                )));
            }
        }
        return Ok(graph);
    }
}

#[derive(Default)]
struct Substitutions {
    replacements: FxHashMap<usize, usize>,
    error: Option<String>,
}

impl Substitutions {
    fn collect(state: &State, active: &[usize], intrinsic: usize) -> Self {
        let mut selection = Self::default();
        for &index in active {
            for dep in &state.packages[index].deps {
                let Some(to) = dep.replacement else { continue };
                if dep.package == intrinsic {
                    selection.error = Some("the compiler intrinsic package cannot be replaced".into());
                    continue;
                }
                if let Some(previous) = selection.replacements.insert(dep.package, to)
                    && previous != to
                {
                    selection.error = Some(format!(
                        "conflicting substitutions for '{}': '{}' and '{}'",
                        state.packages[dep.package].script.display(),
                        state.packages[previous].script.display(),
                        state.packages[to].script.display(),
                    ));
                }
            }
        }
        selection
    }

    fn follow(&mut self, state: &State, package: usize) -> usize {
        let mut target = package;
        let mut path = Vec::new();
        while let Some(&next) = self.replacements.get(&target) {
            if next == target {
                break;
            }
            if path.contains(&target) {
                self.error = Some(format!(
                    "substitution cycle through '{}'",
                    state.packages[target].script.display()
                ));
                return package;
            }
            path.push(target);
            target = next;
        }
        target
    }
}

impl Graph {
    fn new(intrinsic: usize) -> Self {
        let mut graph = Self {
            packages: Vec::new(),
            intrinsic: 0,
            indices: FxHashMap::default(),
        };
        graph.add(0);
        graph.intrinsic = graph.add(intrinsic);
        graph
    }

    fn add(&mut self, package: usize) -> usize {
        *self.indices.entry(package).or_insert_with(|| {
            let index = self.packages.len();
            self.packages.push(package);
            index
        })
    }

    fn discover(&mut self, state: &State, redirects: &mut Substitutions) {
        let mut index = 0;
        while index < self.packages.len() {
            let id = self.packages[index];
            let deps = state.packages[id].deps.iter().map(|dep| dep.package);
            let headers = state
                .targets
                .iter()
                .filter(|target| target.package == id)
                .flat_map(|target| target.ffi_includes.iter().map(|include| include.package));
            for package in deps.chain(headers) {
                let target = redirects.follow(state, package);
                let selected = self.add(target);
                self.indices.insert(package, selected);
            }
            index += 1;
        }
    }

    pub fn selected(&self, package: usize) -> Option<usize> {
        self.packages.iter().position(|id| *id == package)
    }

    pub fn index(&self, package: usize) -> usize {
        self.indices[&package]
    }
}
