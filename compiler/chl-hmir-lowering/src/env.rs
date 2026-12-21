pub(crate) mod function;
pub(crate) mod generation;
pub(crate) mod module;
pub(crate) mod resolver;
pub mod symbols;

use chl_hmir::{
    HMIRDefID, HMIRUnit, HMIRUnitID,
    expr::HMIRExprID,
    ty::{HMIRType, HMIRTypeID, HMIRTypeKind, HMIRUndefined, context::HMIRTypeContext},
};
use chl_lsp_data::{LspDatabase, LspRecorder};
use chl_mir::MIRUnit;
use chl_pipeline_data::{CompilationUnit, GlobalCompilationContext};
use chl_compile_config::{ArchitectureConfig, CompilerConfig};
use rustc_hash::FxHashSet;

use crate::{
    env::{
        generation::GenerationQueue, module::MIRModuleBuilder, resolver::HMIRResolver,
        symbols::HMIRSymbolEnv,
    },
    value::{
        HMIRValue, HMIRValueKind,
        address::Addressable,
        immediate::{HMIRImmValue, HMIRImmediate, ReifyBody},
        staged::Quote,
    },
};

#[derive(Debug)]
pub(crate) struct ActiveTemplate {
    owner: HMIRUnitID,
    argument_defs: FxHashSet<HMIRDefID>,
    argument_quotes: FxHashSet<(HMIRUnitID, HMIRExprID)>,
}

impl ActiveTemplate {
    pub(crate) fn from_bindings(owner: HMIRUnitID, bindings: &[HMIRImmediate]) -> Self {
        let mut active = Self {
            owner,
            argument_defs: FxHashSet::default(),
            argument_quotes: FxHashSet::default(),
        };
        for binding in bindings {
            active.record_imm(binding.value());
        }
        active
    }

    pub(crate) fn record_value(&mut self, value: &HMIRValue) {
        match value.kind() {
            HMIRValueKind::Immediate(imm) => self.record_imm(imm),
            HMIRValueKind::Quote(quote) => self.record_quote(quote.get(), Self::record_value),
            HMIRValueKind::Application(application) => {
                self.record_value(&application.callee);
                for arg in application.args.iter().flatten() {
                    self.record_value(arg);
                }
            }
            _ => {}
        }
    }

    fn record_quote<V>(&mut self, quote: &Quote<V>, mut record: impl FnMut(&mut Self, &V)) {
        self.argument_quotes.insert((quote.source(), quote.root()));
        for captured in quote.captures().values() {
            record(self, captured);
        }
    }

    fn record_imm(&mut self, value: &HMIRImmValue) {
        match value {
            HMIRImmValue::Address(address) => {
                if let Addressable::Def(def) = address.base() {
                    self.argument_defs.insert(*def);
                }
            }
            HMIRImmValue::Application(application) => {
                self.record_imm(application.callee.value());
                for arg in application.args.iter().flatten() {
                    self.record_imm(arg.value());
                }
            }
            HMIRImmValue::Aggregate { fields } => {
                for field in fields {
                    self.record_imm(field);
                }
            }
            HMIRImmValue::Union { payload, .. } => self.record_imm(payload),
            HMIRImmValue::Quote(quote) => {
                self.record_quote(quote.get(), |this, captured| this.record_imm(captured.value()));
            }
            HMIRImmValue::Reify { body, .. } => match body {
                ReifyBody::Code(code) => self.record_imm(code.value()),
                ReifyBody::Closure(quote) => {
                    self.record_quote(quote.get(), |this, captured| {
                        this.record_imm(captured.value())
                    });
                }
            },
            HMIRImmValue::Unit
            | HMIRImmValue::Int(_)
            | HMIRImmValue::Float(_)
            | HMIRImmValue::Constructor { .. }
            | HMIRImmValue::Type(_)
            | HMIRImmValue::Opaque => {}
        }
    }
}

#[derive(Debug)]
pub struct HMIREnvironment<'global, 'hmir> {
    pub(crate) config: &'global CompilerConfig,
    pub(crate) c_interface: bool,
    recorder: Option<LspRecorder<'global>>,
    
    module: MIRModuleBuilder,
    symbols: HMIRSymbolEnv<'global, 'hmir>,
    resolver: HMIRResolver,
    generation: GenerationQueue,
    active_template: Option<ActiveTemplate>,
}

impl<'global, 'hmir> HMIREnvironment<'global, 'hmir> {
    pub fn new(
        global: &'global GlobalCompilationContext,
        source: &CompilationUnit,
        unit: &'hmir HMIRUnit,
    ) -> Self {
        let config = &global.config.compiler;
        Self {
            config,
            c_interface: global.config.header_modules.contains(source.module().as_path()),
            module: MIRModuleBuilder::new(config.architecture.clone()),
            symbols: HMIRSymbolEnv::new(&global.module_db.hmir, unit),
            resolver: HMIRResolver::new(),
            generation: GenerationQueue::new(),
            active_template: None,
            recorder: global.lsp_data.as_ref().map(LspDatabase::recorder),
        }
    }

    // Equivalent types are interchangeable views of one value, so they may differ in constness but never in the
    // ownership obligations of their move semantics, at any depth
    pub fn same_type(&self, a: HMIRTypeID, b: HMIRTypeID) -> bool {
        if self.traits(a).move_semantics != self.traits(b).move_semantics {
            return false;
        }

        let (a, b) = (self.underlying(a), self.underlying(b));
        if self.underlying(self.resolver.types.identity(a))
            == self.underlying(self.resolver.types.identity(b))
        {
            return true;
        }

        if self.strong_id(a).is_some() || self.strong_id(b).is_some() {
            return false;
        }

        match (self.resolve_kind(a), self.resolve_kind(b)) {
            (
                HMIRTypeKind::PointerTo { inner: a, kind: ak },
                HMIRTypeKind::PointerTo { inner: b, kind: bk },
            ) => ak == bk && self.same_type(*a, *b),
            (HMIRTypeKind::Staged(a, x), HMIRTypeKind::Staged(b, y)) => x == y && self.same_type(*a, *b),
            (
                HMIRTypeKind::Undefined(HMIRUndefined::Array { element: a }),
                HMIRTypeKind::Undefined(HMIRUndefined::Array { element: b }),
            ) => self.same_type(*a, *b),
            (
                HMIRTypeKind::ReferenceTo {
                    inner: a,
                    bitfield: a_bitfield,
                    unaligned: a_unaligned,
                },
                HMIRTypeKind::ReferenceTo {
                    inner: b,
                    bitfield: b_bitfield,
                    unaligned: b_unaligned,
                },
            ) => a_bitfield == b_bitfield && a_unaligned == b_unaligned && self.same_type(*a, *b),

            (
                HMIRTypeKind::Array {
                    element: a,
                    length: a_length,
                },
                HMIRTypeKind::Array {
                    element: b,
                    length: b_length,
                },
            ) => a_length == b_length && self.same_type(*a, *b),

            (HMIRTypeKind::Function { signature: a, .. }, HMIRTypeKind::Function { signature: b, .. }) => {
                a.is_variadic() == b.is_variadic()
                    && a.params().len() == b.params().len()
                    && a.params()
                        .iter()
                        .zip(b.params())
                        .all(|(a, b)| self.same_type(*a.ty(), *b.ty()))
                    && self.same_type(*a.return_type(), *b.return_type())
            }

            _ => false,
        }
    }

    pub fn module(&self) -> &MIRModuleBuilder {
        &self.module
    }

    pub fn module_mut(&mut self) -> &mut MIRModuleBuilder {
        &mut self.module
    }

    pub fn symbols(&self) -> &HMIRSymbolEnv<'global, 'hmir> {
        &self.symbols
    }

    pub fn symbols_mut(&mut self) -> &mut HMIRSymbolEnv<'global, 'hmir> {
        &mut self.symbols
    }

    #[allow(private_interfaces)]
    pub fn resolver(&self) -> &HMIRResolver {
        &self.resolver
    }

    #[allow(private_interfaces)]
    pub fn resolver_mut(&mut self) -> &mut HMIRResolver {
        &mut self.resolver
    }

    pub fn generation(&self) -> &GenerationQueue {
        &self.generation
    }

    pub fn generation_mut(&mut self) -> &mut GenerationQueue {
        &mut self.generation
    }

    pub(crate) fn active_template_forbids(&self, id: HMIRDefID) -> bool {
        self.active_template.as_ref().is_some_and(|template| {
            template.owner == id.brand() && !template.argument_defs.contains(&id)
        })
    }

    pub(crate) fn is_active_template_def(&self, id: HMIRDefID) -> bool {
        self.active_template
            .as_ref()
            .is_some_and(|template| template.argument_defs.contains(&id))
    }

    pub(crate) fn is_active_template_quote(&self, source: HMIRUnitID, root: HMIRExprID) -> bool {
        self.active_template
            .as_ref()
            .is_some_and(|template| template.argument_quotes.contains(&(source, root)))
    }

    pub(crate) fn set_active_template(
        &mut self,
        active: Option<ActiveTemplate>,
    ) -> Option<ActiveTemplate> {
        std::mem::replace(&mut self.active_template, active)
    }

    pub(crate) fn lsp(&self) -> Option<&LspRecorder<'global>> {
        self.recorder.as_ref()
    }

    pub(crate) fn lsp_mut(&mut self) -> Option<&mut LspRecorder<'global>> {
        self.recorder.as_mut()
    }

    pub fn finish(self) -> MIRUnit {
        self.module.finish()
    }
}

impl HMIRTypeContext for HMIREnvironment<'_, '_> {
    fn architecture(&self) -> &ArchitectureConfig {
        &self.config.architecture
    }

    fn resolve_type_id(&self, id: HMIRTypeID) -> &HMIRType {
        self.resolver.types.get(id)
    }
}
