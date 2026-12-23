use chl_util::linkage::LinkageMode;

use crate::{body::HMIRBodyContext, expr::HMIRExprID};

#[derive(Debug, Clone)]
pub struct HMIRGlobal {
    pub body: HMIRBodyContext,

    pub linkage: LinkageMode,
    pub explicit_extern: bool,
    pub section: Option<String>,

    pub ty: HMIRExprID,
    pub initializer: Option<HMIRExprID>,
}

#[derive(Debug, Clone)]
pub struct HMIRComptimeGlobal {
    pub body: HMIRBodyContext,
    pub ty: HMIRExprID,
    pub initializer: HMIRExprID,
}

impl HMIRComptimeGlobal {
    pub fn declares_type(&self) -> bool {
        self.body.is_type_kind(self.ty)
    }
}
