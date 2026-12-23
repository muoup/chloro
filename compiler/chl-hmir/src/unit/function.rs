use chl_util::{identifier::CHLIdent, linkage::LinkageMode};

use crate::{
    body::{HMIRBodyContext, HMIRHole, HMIRLocal, HMIRLocalID},
    expr::{HMIRExpr, HMIRExprID, HMIRExprKind},
};

#[derive(Debug, Clone)]
pub struct HMIRFunction {
    pub body: HMIRBodyContext,
    pub prototype: HMIRFnPrototype,
    pub params: Box<[HMIRLocalID]>,
    pub def: Option<HMIRFnDefinition>,
}

#[derive(Debug, Clone)]
pub struct HMIRFnDefinition {
    pub root: HMIRExprID,
    pub address_labels: Vec<CHLIdent>,
    pub transparent: bool,
}

#[derive(Debug, Clone)]
pub struct HMIRFnPrototype {
    pub linkage: LinkageMode,
    pub constexpr: bool,
    pub section: Option<String>,
    pub signature: HMIRFnSignature<HMIRExprID>,
    pub params: Vec<HMIRFnParamDecl>,
    pub defaults: HMIRBodyContext,
}

#[derive(Debug, Clone)]
pub struct HMIRFnParamDecl {
    pub name: Option<CHLIdent>,
    pub default: Option<HMIRExprID>,
    pub default_local: Option<HMIRLocalID>,
    pub inferred: bool,
    pub deduction_site: Option<HMIRExprID>,
}

#[derive(Debug, Clone)]
pub struct HMIRFnSignature<T> {
    pub stage: HMIRFunctionStage,
    pub return_type: T,
    pub params: Vec<HMIRFnParam<T>>,
    pub variadic: bool,
    pub contract: HMIRContract,
}

#[derive(Debug, Clone)]
pub struct HMIRFnParam<T> {
    pub comptime: bool,
    pub ty: T,
}

#[derive(Debug, Clone)]
pub struct HMIRContract {
    pub body: HMIRBodyContext,
    pub params: Box<[HMIRLocalID]>,

    pub safe: bool,
    pub precondition: Option<HMIRExprID>,
    pub postcondition: Option<(Option<HMIRLocalID>, HMIRExprID)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HMIRFunctionStage {
    Runtime,
    Comptime,
}

impl HMIRFunction {
    pub fn prepend_inferred_parameters(
        &mut self,
        locals: impl IntoIterator<Item = (HMIRLocalID, Option<HMIRExprID>)>,
    ) {
        let prototype = &mut self.prototype;
        let mut declarations = Vec::new();
        let mut parameters = Vec::new();
        let mut contract_locals = Vec::new();
        let mut inferred = Vec::new();
        for (local, deduction_site) in locals {
            inferred.push(local);
            let binding = self.body.local(local);
            let span = &binding.span;
            let default = prototype
                .defaults
                .declare_hole(HMIRHole { span: span.clone() });
            let default = prototype.defaults.push_expr(HMIRExpr {
                kind: HMIRExprKind::Hole(default),
                span: span.clone(),
            });
            declarations.push(HMIRFnParamDecl {
                name: None,
                default: Some(default),
                default_local: None,
                inferred: true,
                deduction_site,
            });
            parameters.push(HMIRFnParam {
                comptime: true,
                ty: binding.ty,
            });
            if binding.name.is_none() && !prototype.signature.contract.params.is_empty() {
                let contract = &mut prototype.signature.contract.body;
                let hole = contract.declare_hole(HMIRHole { span: span.clone() });
                let ty = contract.push_expr(HMIRExpr {
                    kind: HMIRExprKind::Hole(hole),
                    span: span.clone(),
                });
                contract_locals.push(contract.declare_local(HMIRLocal {
                    name: None,
                    ty,
                    span: span.clone(),
                    comptime: true,
                }));
            }
        }
        if inferred.is_empty() {
            return;
        }
        prototype.params.splice(0..0, declarations);
        prototype.signature.params.splice(0..0, parameters);
        let contract = &mut prototype.signature.contract;
        if !contract_locals.is_empty() {
            contract_locals.extend_from_slice(&contract.params);
            contract.params = contract_locals.into();
        }
        inferred.extend_from_slice(&self.params);
        self.params = inferred.into();
    }

    pub fn signature(&self) -> &HMIRFnSignature<HMIRExprID> {
        &self.prototype.signature
    }

    pub fn structural_body(&self) -> Option<HMIRExprID> {
        let root = self.transparent_body()?;
        let mut operand = root;
        loop {
            match &self.body.expr(operand).kind {
                crate::expr::HMIRExprKind::BindType { .. } => return None,
                crate::expr::HMIRExprKind::Type(ty) => match &ty.kind {
                    crate::ty::HMIRExprTypeKind::Nominal(nominal) if !nominal.is_strong() => {
                        operand = *nominal.inner();
                    }
                    crate::ty::HMIRExprTypeKind::Nominal(_) => return None,
                    _ => break,
                },
                _ => break,
            }
        }
        Some(root)
    }

    pub fn transparent_body(&self) -> Option<HMIRExprID> {
        self.def
            .as_ref()
            .filter(|def| def.transparent)
            .map(|def| def.root)
    }

    pub fn returns_type(&self) -> bool {
        self.body.is_type_kind(self.prototype.signature.return_type)
    }
}

impl HMIRFnParamDecl {
    pub fn new(
        name: Option<CHLIdent>,
        default: Option<HMIRExprID>,
        default_local: Option<HMIRLocalID>,
    ) -> Self {
        Self {
            name,
            default,
            default_local,
            inferred: false,
            deduction_site: None,
        }
    }
}

impl<T> HMIRFnSignature<T> {
    pub fn is_comptime_param(&self, index: usize) -> bool {
        self.stage == HMIRFunctionStage::Comptime || self.params[index].comptime
    }

    pub fn map<U, E>(
        &self,
        mut ty: impl FnMut(&T) -> Result<U, E>,
    ) -> Result<HMIRFnSignature<U>, E> {
        let params = self
            .params
            .iter()
            .map(|param| {
                Ok(HMIRFnParam {
                    comptime: param.comptime,
                    ty: ty(&param.ty)?,
                })
            })
            .collect::<Result<_, E>>()?;

        Ok(HMIRFnSignature {
            stage: self.stage,
            params,
            return_type: ty(&self.return_type)?,
            variadic: self.variadic,
            contract: self.contract.clone(),
        })
    }
}

impl HMIRContract {
    pub fn is_empty(&self) -> bool {
        !self.safe && self.precondition.is_none() && self.postcondition.is_none()
    }
}

impl Default for HMIRContract {
    fn default() -> Self {
        Self {
            body: HMIRBodyContext::new(),
            params: Box::default(),
            safe: false,
            precondition: None,
            postcondition: None,
        }
    }
}
