use chl_log::CHLResult;
use chl_mir::MIRUnit;

use crate::framework::environment::AnalysisEnvironment;

mod framework;
mod passes {
    pub(crate) mod liveness;
    pub(crate) mod values;
}

pub(crate) mod log;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MIRAnalysisOptions {
    pub liveness: bool,
    pub values: bool,
}

impl Default for MIRAnalysisOptions {
    fn default() -> Self {
        Self {
            liveness: true,
            values: true,
        }
    }
}

pub fn analyze(unit: &MIRUnit, options: MIRAnalysisOptions) -> CHLResult<()> {
    for (_, function) in unit.functions() {
        let Some(body) = function.body() else {
            continue;
        };

        AnalysisEnvironment::new(unit, function, body, options).analyze()?;
    }

    Ok(())
}
