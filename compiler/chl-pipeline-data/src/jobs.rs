#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CompilationStep {
    PreParse,
    HMIR,
    MIR,
    Codegen,
}
