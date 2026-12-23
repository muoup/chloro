use crate::scheduler::run_waves;
use chl_log::error::CHLError;
use chl_pipeline_data::jobs::CompilationStep;
use chl_pipeline_data::{CompilationUnit, GlobalCompilationContext};
use chl_util::format::with_dump_directory;
use rustc_hash::FxHashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailurePolicy {
    Halt,
    Continue,
}

pub struct PipelineFailure {
    pub unit: CompilationUnit,
    pub step: CompilationStep,
    pub error: CHLError,
}

pub struct Pipeline<'a> {
    context: &'a GlobalCompilationContext,
    completed: FxHashSet<CompilationUnit>,
    until: CompilationStep,
    policy: FailurePolicy,
}

impl<'a> Pipeline<'a> {
    pub fn new(context: &'a GlobalCompilationContext, until: CompilationStep) -> Self {
        Self {
            context,
            completed: FxHashSet::default(),
            until,
            policy: FailurePolicy::Halt,
        }
    }

    pub fn policy(mut self, policy: FailurePolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn run(
        &mut self,
        roots: impl IntoIterator<Item = CompilationUnit>,
        on_start: impl FnMut(&CompilationUnit, CompilationStep),
    ) -> Result<(), Vec<PipelineFailure>> {
        let config = &self.context.config;
        with_dump_directory(config.internal_directory.clone(), config.dump, || {
            run_waves(
                self.context,
                &mut self.completed,
                roots,
                self.until,
                self.policy,
                on_start,
            )
        })
    }
}
