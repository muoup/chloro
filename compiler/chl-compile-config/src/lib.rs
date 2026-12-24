mod architecture;
mod flags;
mod strict;

pub use architecture::ArchitectureConfig;
pub use flags::{CodeModel, CompilationFlags, RelocModel, parse_code_model, parse_reloc_model};
pub use strict::StrictFlags;

#[derive(Debug, Clone)]
pub struct CompilerConfig {
    pub architecture: ArchitectureConfig,
    pub backend: CompilerBackend,
    pub optimization_level: OptimizationLevel,
    pub lto: LtoMode,
    pub flags: CompilationFlags,
    pub strict_flags: StrictFlags,
    pub unsafe_flags: UnsafeFlags,
}

impl CompilerConfig {
    pub fn new(backend: CompilerBackend) -> Self {
        Self {
            architecture: ArchitectureConfig::native(),
            backend,
            optimization_level: OptimizationLevel::default(),
            lto: LtoMode::default(),
            flags: CompilationFlags::default(),
            strict_flags: StrictFlags::default(),
            unsafe_flags: UnsafeFlags::default(),
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LtoMode {
    #[default]
    Off,
    Full,
}

pub fn parse_lto_mode(value: &str) -> Result<LtoMode, String> {
    match value {
        "off" => Ok(LtoMode::Off),
        "full" => Ok(LtoMode::Full),
        other => Err(format!("unknown LTO mode '{other}', expected off or full")),
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsafeFlags {
    pub no_assert: bool,
    pub no_analysis: bool,
}

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum OptimizationLevel {
    #[default]
    O0,
    O1,
    O2,
    O3,
    Osize,
    Ofast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompilerBackend {
    Cranelift,
    LLVM,
}
