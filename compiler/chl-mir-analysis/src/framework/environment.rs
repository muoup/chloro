use chl_log::CHLResult;
use chl_mir::{MIRBody, MIRFunction, MIRUnit, expr::visit::successors};

use crate::{
    MIRAnalysisOptions,
    passes::{liveness::Liveness, values::Values},
};

pub struct AnalysisEnvironment<'mir> {
    unit: &'mir MIRUnit,
    function: &'mir MIRFunction,
    body: &'mir MIRBody,

    options: MIRAnalysisOptions,
}

impl<'mir> AnalysisEnvironment<'mir> {
    pub fn new(
        unit: &'mir MIRUnit,
        function: &'mir MIRFunction,
        body: &'mir MIRBody,
        options: MIRAnalysisOptions,
    ) -> Self {
        Self {
            unit,
            function,
            body,
            options,
        }
    }

    pub fn analyze(&self) -> CHLResult<()> {
        let mut liveness = self.options.liveness.then(Liveness::new);
        let mut values = (self.options.values && self.function.prototype().signature.safe())
            .then(Values::new);

        if liveness.is_none() && values.is_none() {
            return Ok(());
        }

        let body = self.body;
        let mut worklist = Vec::new();
        let mut queued = vec![false; body.blocks().count()];

        if let Some(liveness) = &mut liveness {
            liveness.function_entry(self);
        }
        if let Some(values) = &mut values {
            values.function_entry();
        }

        let mut current = Some(body.entry());
        while let Some(block_id) = current {
            if let Some(liveness) = &mut liveness {
                liveness.block_entry(block_id);
            }

            for instruction in body.block(block_id).instructions() {
                if let Some(liveness) = &mut liveness {
                    liveness.analyze_instruction(self, instruction)?;
                }
                if let Some(values) = &mut values {
                    values.analyze_instruction(self, instruction);
                }

                for successor in successors(instruction) {
                    let target = successor.block;
                    let mut changed = false;
                    if let Some(liveness) = &mut liveness {
                        changed |= liveness.merge(self, target, &instruction.token_range)?;
                    }
                    if let Some(values) = &mut values {
                        changed |= values.merge(target);
                    }
                    if changed && !queued[target.index()] {
                        queued[target.index()] = true;
                        worklist.push(target);
                    }
                }
            }

            current = worklist.pop();
            if let Some(next) = current {
                queued[next.index()] = false;
                if let Some(liveness) = &mut liveness {
                    liveness.reload_block(next);
                }
                if let Some(values) = &mut values {
                    values.reload_block(next);
                }
            }
        }

        if let Some(liveness) = &mut liveness {
            liveness.finish(self)?;
        }
        if let Some(values) = &mut values {
            values.finish(self)?;
        }

        Ok(())
    }

    pub fn unit(&self) -> &MIRUnit {
        self.unit
    }

    pub fn function(&self) -> &MIRFunction {
        self.function
    }

    pub fn body(&self) -> &MIRBody {
        self.body
    }
}
