mod lua;
mod schema;

use std::path::{Path, PathBuf};

use chl_log::{
    CHLResult,
    catalogue::driver as catalogue,
    error::{CHLError, context::CHLNoSourceContext},
};

pub use chl_compile_config::{
    CodeModel, CompilationFlags, LtoMode, RelocModel, parse_code_model, parse_lto_mode,
    parse_reloc_model,
};
pub use schema::*;

pub const CONFIG_FILE: &str = "chl.lua";

pub fn find_project_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|directory| directory.join(CONFIG_FILE).is_file())
        .map(Path::to_path_buf)
}

pub fn load_project(root: &Path, core: Option<Core>) -> CHLResult<ProjectConfig> {
    lua::evaluate(&root.join(CONFIG_FILE), core).map_err(|message| {
        CHLError::new(
            catalogue::INVALID_CONFIG.bind(message),
            CHLNoSourceContext::error("project configuration could not be evaluated"),
        )
    })
}
