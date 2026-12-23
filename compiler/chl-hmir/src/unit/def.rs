use chl_hir::ast::{
    modifiers::{HIRSymbolNameScheme, VisibilityMode},
    types::HIRTagKind,
};
use chl_namespace::module::QualifiedName;
use chl_tokens::TokenRange;
use chl_util::{branded_id, linkage::LinkageMode};

use crate::unit::{
    function::HMIRFunction,
    global::{HMIRComptimeGlobal, HMIRGlobal},
    id::HMIRUnitID,
};

branded_id!(HMIRDefID, HMIRUnitID, "def");
branded_id!(HMIRDeclarationPoint, HMIRUnitID, "decl");

#[derive(Debug, Clone)]
pub struct HMIRDef {
    pub name: QualifiedName,
    pub declarations: Vec<HMIRDeclaration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HMIRDeclarationRole {
    Declaration,
    Tentative,
    Definition,
}

#[derive(Debug, Clone)]
pub struct HMIRDeclaration {
    pub point: HMIRDeclarationPoint,
    pub span: TokenRange,
    pub role: HMIRDeclarationRole,
    pub tag: Option<HIRTagKind>,
    pub visibility: VisibilityMode,
    pub naming: Option<HIRSymbolNameScheme>,
    pub kind: HMIRDefKind,
    pub overwrite: bool,
}

#[derive(Debug, Clone)]
pub enum HMIRDefKind {
    Function(Box<HMIRFunction>),
    Global(Box<HMIRGlobal>),
    ComptimeGlobal(Box<HMIRComptimeGlobal>),
}

impl HMIRDef {
    pub fn tag(&self) -> Option<HIRTagKind> {
        self.declarations.first().and_then(|decl| decl.tag)
    }

    pub fn display_name(&self) -> String {
        match self.tag() {
            Some(tag) if self.name.namespace.is_root() => {
                format!("{} {}", tag.prefix(), self.name.name)
            }
            Some(tag) => format!("{}::{} {}", self.name.namespace, tag.prefix(), self.name.name),
            None => self.name.to_string(),
        }
    }

    pub fn linkage(&self) -> LinkageMode {
        let mut linkages = self
            .declarations
            .iter()
            .filter_map(|declaration| match &declaration.kind {
                HMIRDefKind::Function(function) => Some(function.prototype.linkage),
                HMIRDefKind::Global(global) => Some(global.linkage),
                HMIRDefKind::ComptimeGlobal(_) => None,
            });
        let Some(first) = linkages.next() else {
            return LinkageMode::Standard;
        };
        if first == LinkageMode::Static {
            return first;
        }
        linkages
            .rfind(|linkage| *linkage != LinkageMode::Extern)
            .unwrap_or(first)
    }

    pub fn declares_type(&self) -> bool {
        self.declarations.iter().any(|declaration| {
            declaration.tag.is_some()
                || match &declaration.kind {
                    HMIRDefKind::ComptimeGlobal(global) => global.declares_type(),
                    HMIRDefKind::Function(function) => function.returns_type(),
                    HMIRDefKind::Global(_) => false,
                }
        })
    }

    pub fn extend(&mut self, declarations: impl IntoIterator<Item = HMIRDeclaration>) {
        self.declarations.extend(declarations);
        self.declarations.sort_by_key(|declaration| declaration.point);
    }
}
