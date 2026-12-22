use chl_hmir::{HMIRDefID, ty::HMIRTypeID};
use rustc_hash::FxHashMap;

use crate::value::HMIRValue;

#[derive(Debug, Clone)]
pub(crate) enum CompletingSource {
    Global(HMIRDefID),
    Template {
        def: HMIRDefID,
        args: Vec<HMIRValue>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct CompletingAggregate {
    pub source: CompletingSource,
    pub recorded_alignment: Option<usize>,
    pub resolving: bool,
    pub owned_nominals: Vec<HMIRTypeID>,
}

impl CompletingAggregate {
    pub fn new(source: CompletingSource) -> Self {
        Self {
            source,
            recorded_alignment: None,
            resolving: false,
            owned_nominals: Vec::new(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct LayoutCache {
    pub completing: FxHashMap<HMIRTypeID, CompletingAggregate>,
}
