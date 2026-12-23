use std::fmt::{self, Display, Formatter};

use chl_util::linkage::LinkageMode;

use crate::{
    expr::{
        instruction::{
            MIRBasicBlock, MIRInstruction, MIRInstructionKind, MIRInvalidationKind,
            MIRStoreBitfield,
        },
        intrinsic::{
            FloatIntrinsic, IntIntrinsic, MIRAggregateIntrinsic, MIRFloatIntrinsic,
            MIRIntIntrinsic, MIRInternalIntrinsic, MIRIntrinsic, MIRPtrIntrinsic, MIRVAIntrinsic,
            PtrIntrinsic,
        },
    },
    immediate::{MIRAddressable, MIRImmediate},
    ty::{
        MIRBitfieldAccess, MIRField, MIRTypeID, MIRTypeKind, MIRUndefined, interface::MTRegistry,
    },
    unit::{
        MIRGlobalState, MIRGlobalVariable, MIRUnit,
        body::MIRBody,
        function::{MIRFnSignature, MIRFunction},
    },
    value::{
        MIRBindable, MIRBlockTarget, MIRGlobalRef, MIRPlaceID, MIRRegisterID, MIRTarget, MIRValue,
    },
};

impl Display for MIRBlockTarget {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(&self.block, f)
    }
}

impl Display for MIRImmediate {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unit => f.write_str("()"),
            Self::Integer { value, ty } => write!(f, "{value}:{ty:?}"),
            Self::Float { value, ty } => write!(f, "{value}:{ty:?}"),
            Self::Nullptr { .. } => f.write_str("null"),
            Self::Aggregate { fields, .. } => {
                f.write_str("{")?;
                for (index, (field, value)) in fields.iter().enumerate() {
                    if index != 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{field}: {value}")?;
                }
                f.write_str("}")
            }
            Self::Address {
                base: MIRAddressable::Block { function, label },
                ..
            } => write!(f, "label {function}::{label}"),
            Self::Address { base, offset } => write!(f, "&{base:?} + {offset}"),
            Self::String { value, offset } => {
                write!(f, "{value:?}")?;
                if *offset != 0 {
                    write!(f, " + {offset}")?;
                }
                Ok(())
            }
            Self::Undefined => f.write_str("undefined"),
        }
    }
}

impl Display for MIRGlobalRef {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "global {}", self.global)?;
        if self.offset != 0 {
            write!(f, " + {}", self.offset)?;
        }
        Ok(())
    }
}

impl Display for MIRValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Register(value) => Display::fmt(value, f),
            Self::PlaceRef { place, .. } => Display::fmt(place, f),
            Self::GlobalRef(value) => Display::fmt(value, f),
            Self::Indirect { value, .. } => write!(f, "*{value}"),
            Self::Immediate(value) => Display::fmt(value, f),
        }
    }
}

impl Display for MIRFnSignature {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("fn (")?;
        for (index, parameter) in self.params().iter().enumerate() {
            if index != 0 {
                f.write_str(", ")?;
            }
            if let Some(name) = parameter.name() {
                write!(f, "{name}: ")?;
            }
            Display::fmt(&parameter.ty(), f)?;
        }
        if self.variadic() {
            if !self.params().is_empty() {
                f.write_str(", ")?;
            }
            f.write_str("...")?;
        }
        write!(f, ") -> {}", self.return_type())
    }
}

impl Display for MIRGlobalState {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::External => f.write_str("external"),
            Self::ZeroInitialized => f.write_str("zero"),
            Self::Initialized(value) => Display::fmt(value, f),
        }
    }
}

impl Display for MIRUnit {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(&self.display_pretty(), f)
    }
}

pub struct MIRDisplay<'a> {
    unit: &'a MIRUnit,
}

impl MIRUnit {
    pub fn display_pretty(&self) -> MIRDisplay<'_> {
        MIRDisplay { unit: self }
    }
}

impl Display for MIRDisplay<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut types = TypePrinter::new(self.unit.types());

        for (i, global) in self.unit.globals() {
            if i.index() != 0 {
                f.write_str("\n")?;
            }
            write_global(f, global, &mut types)?;
        }

        for (i, function) in self.unit.functions() {
            if i.index() != 0 {
                f.write_str("\n")?;
            }
            MIRPrinter {
                f,
                unit: self.unit,
                function,
                types: &mut types,
            }
            .write_function()?;
        }

        Ok(())
    }
}

pub(crate) struct TypePrinter<'a, T: MTRegistry + Sized> {
    registry: &'a T,
    active: Vec<MIRTypeID>,
}

impl<'a, T: MTRegistry + Sized> TypePrinter<'a, T> {
    pub(crate) fn new(registry: &'a T) -> Self {
        Self {
            registry,
            active: Vec::new(),
        }
    }

    pub(crate) fn write(&mut self, f: &mut Formatter<'_>, id: MIRTypeID) -> fmt::Result {
        if self.active.contains(&id) {
            return write!(f, "t{}", id.index());
        }

        let Some(definition) = self.registry.definition(id) else {
            return write!(f, "<invalid t{}>", id.index());
        };

        if is_aggregate(definition.kind())
            && let Some(name) = self.registry.debug_name(id)
        {
            return f.write_str(name);
        }

        let kind = definition.kind().clone();
        self.active.push(id);
        let result = self.write_kind(f, &kind);
        self.active.pop();
        result
    }

    fn write_kind(&mut self, f: &mut Formatter<'_>, kind: &MIRTypeKind) -> fmt::Result {
        match kind {
            MIRTypeKind::Void => f.write_str("void"),
            MIRTypeKind::Integer { ty } => write!(f, "i{}", ty.bits()),
            MIRTypeKind::Float { ty } => write!(f, "f{}", ty.bytes() * 8),
            MIRTypeKind::Str => f.write_str("str"),
            MIRTypeKind::PointerTo { inner } => {
                f.write_str("*")?;
                self.write(f, *inner)
            }
            MIRTypeKind::MemoryReference { inner, .. } => {
                f.write_str("&")?;
                self.write(f, *inner)
            }
            MIRTypeKind::Array { inner, length } => {
                f.write_str("[")?;
                self.write(f, *inner)?;
                write!(f, "; {length}]")
            }
            MIRTypeKind::Structured { fields, packed } => {
                if *packed {
                    f.write_str("packed ")?;
                }
                f.write_str("struct {")?;
                self.write_fields(f, fields)?;
                f.write_str("}")
            }
            MIRTypeKind::Union { variants, packed } => {
                if *packed {
                    f.write_str("packed ")?;
                }
                f.write_str("union {")?;
                self.write_fields(f, variants)?;
                f.write_str("}")
            }
            MIRTypeKind::TaggedUnion { variants } => {
                f.write_str("tagged union {")?;
                self.write_fields(f, variants)?;
                f.write_str("}")
            }
            MIRTypeKind::Function { signature } => {
                f.write_str("fn(")?;
                for (index, parameter) in signature.params().iter().enumerate() {
                    if index != 0 {
                        f.write_str(", ")?;
                    }
                    self.write(f, parameter.ty())?;
                }
                f.write_str(") -> ")?;
                self.write(f, signature.return_type())
            }
            MIRTypeKind::Undefined(undefined) => {
                f.write_str("undefined ")?;
                match undefined {
                    MIRUndefined::Struct => f.write_str("struct"),
                    MIRUndefined::Union => f.write_str("union"),
                    MIRUndefined::TaggedUnion => f.write_str("tagged union"),
                    MIRUndefined::Enum => f.write_str("enum"),
                    MIRUndefined::Array { element, flexible } => {
                        if *flexible {
                            f.write_str("flexible ")?;
                        }
                        self.write(f, *element)?;
                        f.write_str("[]")
                    }
                }
            }
            MIRTypeKind::Builtin { name, layout } => {
                write!(f, "builtin {name}[{} bytes]", layout.size())
            }
        }
    }

    fn write_fields(&mut self, f: &mut Formatter<'_>, fields: &[MIRField]) -> fmt::Result {
        for (index, field) in fields.iter().enumerate() {
            if index != 0 {
                f.write_str(", ")?;
            }
            if let Some(name) = field.name() {
                write!(f, "{name}: ")?;
            } else {
                write!(f, "field_{index}: ")?;
            }
            self.write(f, field.ty())?;
            if let MIRField::Bitfield { width, .. } = field {
                write!(f, ":{width}")?;
            }
        }
        Ok(())
    }
}

fn is_aggregate(kind: &MIRTypeKind) -> bool {
    matches!(
        kind,
        MIRTypeKind::Structured { .. }
            | MIRTypeKind::Union { .. }
            | MIRTypeKind::TaggedUnion { .. }
    )
}

fn write_global<T: MTRegistry>(
    f: &mut Formatter<'_>,
    global: &MIRGlobalVariable,
    types: &mut TypePrinter<'_, T>,
) -> fmt::Result {
    match global.linkage() {
        LinkageMode::Extern => f.write_str("extern ")?,
        LinkageMode::Static => f.write_str("static ")?,
        LinkageMode::Standard => {}
    }
    write!(f, "@{}: ", global.name())?;

    if !global.is_mutable() {
        f.write_str("const ")?;
    }
    types.write(f, global.ty())?;
    match global.state() {
        MIRGlobalState::External => f.write_str(";")?,
        MIRGlobalState::ZeroInitialized => f.write_str(" = zero;")?,
        MIRGlobalState::Initialized(value) => {
            f.write_str(" = ")?;
            Display::fmt(value, f)?;
            f.write_str(";")?;
        }
    }

    writeln!(f)
}

struct MIRPrinter<'a, 'b, 'c, T: MTRegistry> {
    f: &'a mut Formatter<'b>,
    unit: &'c MIRUnit,
    function: &'c MIRFunction,
    types: &'a mut TypePrinter<'c, T>,
}

impl<T: MTRegistry> MIRPrinter<'_, '_, '_, T> {
    fn write_function(&mut self) -> fmt::Result {
        write!(self.f, "fn @{}(", self.function.prototype().display_name())?;
        for (index, parameter) in self
            .function
            .prototype()
            .signature
            .params()
            .iter()
            .enumerate()
        {
            if index != 0 {
                self.f.write_str(", ")?;
            }
            if let Some(name) = parameter.name() {
                write!(self.f, "%{name}: ")?;
            } else {
                write!(self.f, "%arg{index}: ")?;
            }
            self.types.write(self.f, parameter.ty())?;
        }
        if self.function.prototype().signature.variadic() {
            if !self.function.prototype().signature.params().is_empty() {
                self.f.write_str(", ")?;
            }
            self.f.write_str("...")?;
        }
        self.f.write_str(") -> ")?;
        self.types
            .write(self.f, self.function.prototype().signature.return_type())?;
        write!(self.f, " /* {} */", self.function.prototype().symbol_name)?;

        match self.function.body() {
            Some(body) => self.write_body(body),
            None => self.f.write_str(";"),
        }
    }

    fn write_body(&mut self, body: &MIRBody) -> fmt::Result {
        self.f.write_str(" {\n")?;
        for (id, place) in body.places() {
            self.f.write_str("    let ")?;
            self.write_place_name(id)?;
            self.f.write_str(": ")?;
            if place.nodrop() {
                self.f.write_str("@nodrop ")?;
            }
            self.types.write(self.f, place.ty())?;
            self.f.write_str(";\n")?;
        }
        for (_, block) in body.blocks() {
            self.write_block(block)?;
        }
        self.f.write_str("}")
    }

    fn write_block(&mut self, block: &MIRBasicBlock) -> fmt::Result {
        write!(self.f, "    {}", block.id())?;
        if let Some(name) = &block.debug_name() {
            write!(self.f, " /* {name} */")?;
        }
        self.f.write_str(":\n")?;
        for instruction in block.instructions() {
            self.f.write_str("        ")?;
            self.write_instruction(instruction)?;
            self.f.write_str(";\n")?;
        }
        Ok(())
    }

    fn write_instruction(&mut self, instruction: &MIRInstruction) -> fmt::Result {
        match &instruction.kind {
            MIRInstructionKind::RequireLive { place } => {
                self.f.write_str("require_live ")?;
                self.write_place_name(*place)
            }
            MIRInstructionKind::Initialize { place } => {
                self.f.write_str("initialize ")?;
                self.write_place_name(*place)
            }
            MIRInstructionKind::Invalidate { place, kind } => {
                self.f.write_str(match kind {
                    MIRInvalidationKind::Leak => "leak ",
                    MIRInvalidationKind::Move => "move ",
                    MIRInvalidationKind::Drop => "drop ",
                })?;
                self.write_place_name(*place)
            }
            MIRInstructionKind::Lift {
                out,
                source,
                origin,
            } => {
                self.write_definition(&MIRTarget::Register(*out))?;
                self.f.write_str("lift ")?;
                self.write_target(source)?;
                self.f.write_str(" from ")?;
                self.write_bindable(origin)
            }
            MIRInstructionKind::BindLifetime { bind, bind_to: to } => {
                self.f.write_str("bind ")?;
                self.write_bindable(bind)?;
                self.f.write_str(" to ")?;
                self.write_place_name(*to)
            }
            MIRInstructionKind::Store {
                target,
                value,
                bitfield,
                ..
            } => {
                if let Some(MIRStoreBitfield::Target(access)) = bitfield {
                    self.write_target(target)?;
                    self.write_bitfield_access(access)?;
                    self.f.write_str(" = ")?;
                } else {
                    self.write_definition(target)?;
                }
                self.write_value(value)?;
                if let Some(MIRStoreBitfield::Source(access)) = bitfield {
                    self.write_bitfield_access(access)?;
                }
                Ok(())
            }
            MIRInstructionKind::Call { out, callee, args } => {
                if let Some(out) = out {
                    self.write_definition(&MIRTarget::Register(*out))?;
                }
                self.write_value(callee)?;
                self.f.write_str("(")?;
                self.write_values(args)?;
                self.f.write_str(")")
            }
            MIRInstructionKind::IntrinsicOp(intrinsic) => {
                if let MIRIntrinsic::Internal(MIRInternalIntrinsic::AdoptPlace { place, .. }) =
                    intrinsic
                {
                    self.write_place_name(*place)?;
                    self.f.write_str(" = ")?;
                } else if let Some(out) = intrinsic.output_target() {
                    self.write_definition(out)?;
                }
                self.write_intrinsic(intrinsic)
            }
            MIRInstructionKind::Return { value } => {
                self.f.write_str("return")?;
                if let Some(value) = value {
                    self.f.write_str(" ")?;
                    self.write_value(value)?;
                }
                Ok(())
            }
            MIRInstructionKind::Jump { target } => write!(self.f, "goto {}", target.block),
            MIRInstructionKind::Branch {
                cond,
                true_target,
                false_target,
            } => {
                self.f.write_str("if ")?;
                self.write_value(cond)?;
                write!(
                    self.f,
                    " goto {} else goto {}",
                    true_target.block, false_target.block
                )
            }
            MIRInstructionKind::CaseBranch {
                value,
                signed,
                cases,
                default,
            } => {
                self.f
                    .write_str(if *signed { "switch.signed " } else { "switch " })?;
                self.write_value(value)?;
                self.f.write_str(" {")?;
                for (index, (case_value, target)) in cases.iter().enumerate() {
                    if index != 0 {
                        self.f.write_str(",")?;
                    }
                    write!(self.f, " {case_value} => {}", target.block)?;
                }
                if let Some(default) = default {
                    if !cases.is_empty() {
                        self.f.write_str(",")?;
                    }
                    write!(self.f, " _ => {}", default.block)?;
                }
                self.f.write_str(" }")
            }
            MIRInstructionKind::IndirectJump { address, targets } => {
                self.f.write_str("goto *")?;
                self.write_value(address)?;
                self.f.write_str(" [")?;
                for (index, target) in targets.iter().enumerate() {
                    if index != 0 {
                        self.f.write_str(", ")?;
                    }
                    Display::fmt(&target.block, self.f)?;
                }
                self.f.write_str("]")
            }
            MIRInstructionKind::Unreachable => self.f.write_str("unreachable"),
        }
    }

    fn write_call(
        &mut self,
        path: &str,
        args: impl FnOnce(&mut Self) -> fmt::Result,
    ) -> fmt::Result {
        write!(self.f, "@intrinsic.{path}(")?;
        args(self)?;
        self.f.write_str(")")
    }

    fn write_unary(&mut self, path: &str, value: &MIRValue) -> fmt::Result {
        self.write_call(path, |this| this.write_value(value))
    }

    fn write_binary(&mut self, path: &str, lhs: &MIRValue, rhs: &MIRValue) -> fmt::Result {
        self.write_call(path, |this| {
            this.write_value(lhs)?;
            this.f.write_str(", ")?;
            this.write_value(rhs)
        })
    }

    fn write_value_type(&mut self, path: &str, value: &MIRValue, ty: MIRTypeID) -> fmt::Result {
        self.write_call(path, |this| {
            this.write_value(value)?;
            this.f.write_str(", ")?;
            this.types.write(this.f, ty)
        })
    }

    fn write_bitfield_access(&mut self, access: &MIRBitfieldAccess) -> fmt::Result {
        write!(
            self.f,
            ".bits[{}:{}{}]",
            access.bit_offset,
            access.bit_width,
            if access.signed { ", signed" } else { "" }
        )
    }

    fn write_intrinsic(&mut self, intrinsic: &MIRIntrinsic) -> fmt::Result {
        match intrinsic {
            MIRIntrinsic::Int { op, .. } => self.write_int_intrinsic(op),
            MIRIntrinsic::Float { op, .. } => self.write_float_intrinsic(op),
            MIRIntrinsic::Pointer { op, .. } => self.write_pointer_intrinsic(op),
            MIRIntrinsic::Aggregate(op) => self.write_aggregate_intrinsic(op),
            MIRIntrinsic::Internal(op) => self.write_internal_intrinsic(op),
            MIRIntrinsic::VA(op) => self.write_va_intrinsic(op),
        }
    }

    fn write_int_intrinsic(&mut self, intrinsic: &MIRIntIntrinsic) -> fmt::Result {
        match intrinsic {
            IntIntrinsic::Unary { op, value } => self.write_unary(op.name(), value),
            IntIntrinsic::Binary { op, lhs, rhs } => self.write_binary(op.name(), lhs, rhs),
            IntIntrinsic::Cast { value, sign_extend } => {
                self.write_call("int.int_cast", |this| {
                    this.write_value(value)?;
                    write!(this.f, ", {sign_extend}")
                })
            }
            IntIntrinsic::ToFloat { value, signed } => self.write_unary(
                if *signed {
                    "int.to_float.signed"
                } else {
                    "int.to_float.unsigned"
                },
                value,
            ),
            IntIntrinsic::ToPtr { value, sign_extend } => self.write_unary(
                if *sign_extend {
                    "int.to_ptr.signed"
                } else {
                    "int.to_ptr.unsigned"
                },
                value,
            ),
        }
    }

    fn write_float_intrinsic(&mut self, intrinsic: &MIRFloatIntrinsic) -> fmt::Result {
        match intrinsic {
            FloatIntrinsic::Unary { op, value } => self.write_unary(op.name(), value),
            FloatIntrinsic::Binary { op, lhs, rhs } => self.write_binary(op.name(), lhs, rhs),
            FloatIntrinsic::Cast { value } => self.write_unary("float.cast", value),
            FloatIntrinsic::ToInt { value, signed } => self.write_unary(
                if *signed {
                    "float.to_int.signed"
                } else {
                    "float.to_int.unsigned"
                },
                value,
            ),
        }
    }

    fn write_pointer_intrinsic(&mut self, intrinsic: &MIRPtrIntrinsic) -> fmt::Result {
        match intrinsic {
            PtrIntrinsic::Strided {
                op,
                lhs,
                rhs,
                stride,
            } => self.write_call(op.name(), |this| {
                this.write_value(lhs)?;
                this.f.write_str(", ")?;
                this.write_value(rhs)?;
                if *stride != 1 {
                    write!(this.f, ", {stride}")?;
                }
                Ok(())
            }),
            PtrIntrinsic::Compare { op, lhs, rhs } => self.write_binary(op.name(), lhs, rhs),
            PtrIntrinsic::ToInt { ptr } => self.write_unary("pointer.to_int", ptr),
        }
    }

    fn write_internal_intrinsic(&mut self, intrinsic: &MIRInternalIntrinsic) -> fmt::Result {
        match intrinsic {
            MIRInternalIntrinsic::AdoptPlace { address, .. } => {
                self.write_unary("internal.adopt_place", address)
            }
            MIRInternalIntrinsic::PlaceAddress { place, .. } => {
                self.write_call("internal.place_address", |this| {
                    this.write_place_name(*place)
                })
            }
            MIRInternalIntrinsic::Bitcast {
                value, target_ty, ..
            } => self.write_value_type("internal.bitcast", value, *target_ty),
            MIRInternalIntrinsic::Assert { condition, message } => {
                self.write_call("internal.assert", |this| {
                    this.write_value(condition)?;
                    write!(this.f, ", {message:?}")
                })
            }
            MIRInternalIntrinsic::Assume { condition } => {
                self.write_unary("internal.assume", condition)
            }
            MIRInternalIntrinsic::Trap => self.write_call("internal.trap", |_| Ok(())),
        }
    }

    fn write_va_intrinsic(&mut self, intrinsic: &MIRVAIntrinsic) -> fmt::Result {
        match intrinsic {
            MIRVAIntrinsic::VaStart { list, last } => self.write_binary("va.start", list, last),
            MIRVAIntrinsic::VaEnd { list } => self.write_unary("va.end", list),
            MIRVAIntrinsic::VaArg { list, ty, .. } => self.write_value_type("va.arg", list, *ty),
        }
    }

    fn write_aggregate_intrinsic(&mut self, intrinsic: &MIRAggregateIntrinsic) -> fmt::Result {
        match intrinsic {
            MIRAggregateIntrinsic::SumIndex { value, sum_ty, .. } => {
                self.write_value_type("aggregate.sum_index", value, *sum_ty)
            }
            MIRAggregateIntrinsic::SumVariant {
                base,
                variant,
                sum_ty,
                ..
            } => self.write_call("aggregate.sum_variant", |this| {
                this.write_value(base)?;
                write!(this.f, ", {variant}, ")?;
                this.types.write(this.f, *sum_ty)
            }),
            MIRAggregateIntrinsic::AggregateInit { ty, fields, .. } => {
                self.write_call("aggregate.init", |this| {
                    this.types.write(this.f, *ty)?;
                    for (field, value) in fields {
                        write!(this.f, ", {field}: ")?;
                        this.write_value(value)?;
                    }
                    Ok(())
                })
            }
            MIRAggregateIntrinsic::StructField {
                base,
                field,
                struct_ty,
                ..
            } => self.write_call("aggregate.struct_field", |this| {
                this.write_value(base)?;
                write!(this.f, ", {field}, ")?;
                this.types.write(this.f, *struct_ty)
            }),
        }
    }

    fn write_values(&mut self, values: &[MIRValue]) -> fmt::Result {
        for (index, value) in values.iter().enumerate() {
            if index != 0 {
                self.f.write_str(", ")?;
            }
            self.write_value(value)?;
        }
        Ok(())
    }

    fn write_value(&mut self, value: &MIRValue) -> fmt::Result {
        match value {
            MIRValue::Register(register) => self.write_register_name(*register),
            MIRValue::PlaceRef { place, .. } => self.write_place_name(*place),
            MIRValue::GlobalRef(global) => self.write_global_ref(*global),
            MIRValue::Indirect { value, .. } => {
                self.f.write_str("*")?;
                self.write_value(value.as_ref())
            }
            MIRValue::Immediate(immediate) => self.write_immediate(immediate),
        }
    }

    fn write_immediate(&mut self, immediate: &MIRImmediate) -> fmt::Result {
        match immediate {
            MIRImmediate::Address {
                base: MIRAddressable::Function(function_id),
                offset: 0,
            } => {
                if let Some(function) = self.unit.function(*function_id) {
                    write!(self.f, "@{}", function.prototype().display_name())
                } else {
                    Display::fmt(function_id, self.f)
                }
            }
            MIRImmediate::Aggregate { fields, .. } => {
                self.f.write_str("{")?;
                for (index, (field, value)) in fields.iter().enumerate() {
                    if index != 0 {
                        self.f.write_str(", ")?;
                    }
                    write!(self.f, "{field}: ")?;
                    Display::fmt(value, self.f)?;
                }
                self.f.write_str("}")
            }
            _ => Display::fmt(immediate, self.f),
        }
    }

    fn write_bindable(&mut self, bindable: &MIRBindable) -> fmt::Result {
        match bindable {
            MIRBindable::Register(register) => self.write_register_name(*register),
            MIRBindable::Place(place) => self.write_place_name(*place),
        }
    }

    fn write_place_name(&mut self, place: MIRPlaceID) -> fmt::Result {
        if let Some(place) = self.function.body().map(|body| body.place(place))
            && let Some(name) = place.debug_name()
        {
            return write!(self.f, "%{name}");
        }
        Display::fmt(&place, self.f)
    }

    fn write_register_name(&mut self, register: MIRRegisterID) -> fmt::Result {
        if let Some(register) = self.function.body().map(|body| body.register(register))
            && let Some(name) = register.debug_name()
        {
            return write!(self.f, "%{name}");
        }
        Display::fmt(&register, self.f)
    }

    fn write_global_ref(&mut self, global: MIRGlobalRef) -> fmt::Result {
        if let Some(var) = self.unit.global(global.global) {
            write!(self.f, "@{}", var.name())?;
        } else {
            Display::fmt(&global.global, self.f)?;
        }
        if global.offset != 0 {
            write!(self.f, " + {}", global.offset)?;
        }
        Ok(())
    }

    fn write_target(&mut self, target: &MIRTarget) -> fmt::Result {
        match target {
            MIRTarget::Place(place) => self.write_place_name(*place),
            MIRTarget::Global(global) => self.write_global_ref(*global),
            MIRTarget::Register(register) => self.write_register_name(*register),
            MIRTarget::Indirect { value, .. } => {
                self.f.write_str("*")?;
                self.write_value(value)
            }
        }
    }

    fn write_definition(&mut self, target: &MIRTarget) -> fmt::Result {
        self.write_target(target)?;
        if let MIRTarget::Register(register) = target
            && let Some(body) = self.function.body()
        {
            self.f.write_str(" : ")?;
            self.types.write(self.f, body.register(*register).ty())?;
        }
        self.f.write_str(" = ")
    }
}
