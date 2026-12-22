use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Lua, Result};

use super::values::fail;
use crate::config::CompilationFlags;
use crate::config::schema::{
    DEBUG_PROFILE, IncludeSpec, LibraryConfig, LinkEntry, ProfileSettings, TargetKind,
};

pub(super) type Shared = Rc<RefCell<State>>;

#[derive(Default)]
pub(super) struct State {
    pub current: usize,
    pub core_override: Option<(usize, usize)>,
    pub packages: Vec<PackageDraft>,
    pub targets: Vec<TargetDraft>,
}

pub(super) struct PackageDraft {
    pub script: PathBuf,
    pub name: Option<String>,
    pub prefix: Option<String>,
    pub source_root: Option<PathBuf>,
    pub deps: Vec<Dependency>,
    pub library: Option<LibraryConfig>,
    pub includes: Vec<IncludeSpec>,
    pub defines: Vec<(String, String)>,
    pub objects: Vec<PathBuf>,
    pub links: Vec<LinkEntry>,
    pub flags: CompilationFlags,
    pub profiles: Vec<ProfileDraft>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DepPrefix {
    Default,
    Unmounted,
    Explicit(String),
}

pub(super) struct Dependency {
    pub package: usize,
    pub prefix: DepPrefix,
    pub replacement: Option<usize>,
}

pub(super) struct ProfileDraft {
    pub name: String,
    pub base: Option<usize>,
    pub settings: ProfileSettings,
}

pub(super) struct TargetDraft {
    pub name: String,
    pub kind: TargetKind,
    pub package: usize,
    pub matches: Vec<String>,
    pub excludes: Vec<String>,
    pub headers: Vec<String>,
    pub ffi_includes: Vec<FfiIncludeDraft>,
    pub flags: CompilationFlags,
}

pub(super) struct FfiIncludeDraft {
    pub package: usize,
    pub name: String,
    pub prefix: Option<String>,
}

impl PackageDraft {
    pub fn new(script: PathBuf) -> Self {
        Self {
            script,
            name: None,
            prefix: None,
            source_root: None,
            deps: Vec::new(),
            library: None,
            includes: Vec::new(),
            defines: Vec::new(),
            objects: Vec::new(),
            links: Vec::new(),
            flags: CompilationFlags::default(),
            profiles: vec![ProfileDraft {
                name: DEBUG_PROFILE.into(),
                base: None,
                settings: ProfileSettings::default(),
            }],
        }
    }

    pub fn label(&self) -> String {
        match &self.name {
            Some(name) => format!("package '{name}'"),
            None => format!("'{}'", self.script.display()),
        }
    }
}

impl State {
    pub fn intern(&mut self, script: PathBuf) -> usize {
        if let Some(index) = self.packages.iter().position(|package| package.script == script) {
            return index;
        }
        self.packages.push(PackageDraft::new(script));
        self.packages.len() - 1
    }

    pub fn directory(&self) -> PathBuf {
        self.packages[self.current]
            .script
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    }

    pub fn package(&mut self) -> &mut PackageDraft {
        &mut self.packages[self.current]
    }

    pub fn owned_target(&self, lua: &Lua, index: usize) -> Result<&TargetDraft> {
        let target = &self.targets[index];
        if target.package != self.current {
            return Err(fail(
                lua,
                format!("target '{}' belongs to another package and cannot be changed here", target.name),
            ));
        }
        Ok(target)
    }
}
