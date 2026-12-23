use chl_util::identifier::CHLIdent;

use crate::types::{LMIRFloatType, LMIRIntegerType, LMIRType, LMIRTypeKind, TypeSize};
use crate::{
    FloatIntrinsic, IntIntrinsic, LMIRBasicBlock, LMIRBlockTarget, LMIRFunction,
    LMIRFunctionPrototype, LMIRFunctionSignature, LMIRGlobalInitializer, LMIRGlobalState,
    LMIRGlobalType, LMIRInstruction, LMIRInstructionKind, LMIRRegister, LMIRUnit, LMIRValue,
    PtrIntrinsic,
};
use std::fmt::{Display, Formatter};

impl Display for LMIRUnit {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "LMIR Program:")?;

        for global in self.global_vars.iter() {
            writeln!(f, "{} :: {}", global.name, global.ty)?;
        }

        for func in self.fn_defs.iter() {
            writeln!(f, "{func}")?;
        }

        Ok(())
    }
}

impl Display for LMIRFunction {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "{}:", self.prototype)?;

        for block in self.blocks.iter() {
            writeln!(f, "{block}")?;
        }

        Ok(())
    }
}

impl Display for LMIRBasicBlock {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, ".{}", self.id)?;
        if !self.params.is_empty() {
            f.write_str("(")?;
            for (index, param) in self.params.iter().enumerate() {
                if index != 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{}: {}", param.register, param.ty)?;
            }
            f.write_str(")")?;
        }
        writeln!(
            f,
            ":   ({})",
            self.debug_name
                .as_ref()
                .map(CHLIdent::as_str)
                .unwrap_or("unnamed")
        )?;

        for instruction in self.body.iter() {
            writeln!(f, "\t{instruction}")?;
        }

        Ok(())
    }
}

impl Display for LMIRFunctionSignature {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "fn(")?;

        for (i, arg) in self.params.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{}", arg.ty)?;
        }

        write!(f, ") -> {}", self.return_type)
    }
}

impl Display for LMIRFunctionPrototype {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} :: {}", self.name, self.signature())
    }
}

impl Display for LMIRGlobalType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            LMIRGlobalType::StringLiteral(s) => {
                write!(f, "string_literal \"{}\"", s.replace('\n', "\\n"))
            }
            LMIRGlobalType::Variable { ty, state } => {
                if matches!(state, LMIRGlobalState::External) {
                    write!(f, "variable {ty} external")
                } else {
                    write!(f, "variable {ty} = {state}")
                }
            }
        }
    }
}

impl Display for LMIRGlobalState {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::External => f.write_str("external"),
            Self::ZeroInitialized => f.write_str("zero"),
            Self::Initialized(initializer) => Display::fmt(initializer, f),
        }
    }
}

impl Display for LMIRGlobalInitializer {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Integer { value, ty } => write!(f, "{value}:{}", integer_width(*ty)),
            Self::Float { value, ty } => write!(f, "{value}:{}", float_name(*ty)),
            Self::Aggregate { fields } => {
                f.write_str("{")?;
                for (index, value) in fields.iter().enumerate() {
                    if index != 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{}: {}", value.0, value.1)?;
                }
                f.write_str("}")
            }
            Self::Overlay { ty, value } => write!(f, "{ty} {value}"),
            Self::Global { global, offset } => {
                write!(f, "global({global})")?;
                if *offset != 0 {
                    write!(f, " + {offset}")?;
                }
                Ok(())
            }
            Self::Function(function) => write!(f, "function({function})"),
            Self::BlockAddress { function, block } => write!(f, "block({function}::{block})"),
            Self::Null => f.write_str("null"),
        }
    }
}

fn integer_width(ty: LMIRIntegerType) -> u16 {
    match ty {
        LMIRIntegerType::I1 => 1,
        LMIRIntegerType::I8 => 8,
        LMIRIntegerType::I16 => 16,
        LMIRIntegerType::I32 => 32,
        LMIRIntegerType::I64 => 64,
        LMIRIntegerType::I128 => 128,
    }
}

fn float_name(ty: LMIRFloatType) -> &'static str {
    match ty {
        LMIRFloatType::F32 => "f32",
        LMIRFloatType::F64 => "f64",
    }
}

impl Display for LMIRBlockTarget {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.block)?;
        if self.args.is_empty() {
            return Ok(());
        }

        f.write_str("(")?;
        for (index, argument) in self.args.iter().enumerate() {
            if index != 0 {
                f.write_str(", ")?;
            }
            write!(f, "{argument}")?;
        }
        f.write_str(")")
    }
}

impl Display for LMIRRegister {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "%{}", self.name)
    }
}

impl Display for LMIRValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            LMIRValue::NULL => write!(f, "null"),
            LMIRValue::ParameterRef(index) => write!(f, "@param.{index}"),
            LMIRValue::IntImmediate { val, ty } => write!(f, "{ty} {val}"),
            LMIRValue::FloatImmediate { val, ty } => write!(f, "{ty} {val}"),
            LMIRValue::BlockAddress { function, block } => write!(f, "{function}::{block}"),
            LMIRValue::Global(id) => write!(f, "g{id}"),
            LMIRValue::Register { register, ty } => write!(f, "{ty} {register}"),
        }
    }
}

impl Display for LMIRInstruction {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        if let Some(result) = &self.result {
            write!(f, "{} = ", result)?;
        }

        match &self.kind {
            LMIRInstructionKind::Alias { value } => {
                write!(f, "{value}")
            }
            LMIRInstructionKind::Allocate { ty, .. } => {
                write!(f, "alloca {ty}")
            }
            LMIRInstructionKind::Store {
                value,
                memory,
                ty,
                volatile,
            } => {
                let vol = if *volatile { " volatile" } else { "" };
                write!(f, "store{vol} ({ty}) {value}, {memory}")
            }
            LMIRInstructionKind::Memcpy {
                dest,
                src,
                size,
                volatile,
                ..
            } => {
                let vol = if *volatile { " volatile" } else { "" };
                write!(f, "memcpy{vol} {dest}, {src}, {size}")
            }
            LMIRInstructionKind::Load {
                memory,
                ty,
                volatile,
                ..
            } => {
                let vol = if *volatile { " volatile" } else { "" };
                write!(f, "load{vol} {ty}, {memory}")
            }
            LMIRInstructionKind::ZeroMemory {
                memory,
                ty,
                volatile,
            } => {
                let vol = if *volatile { " volatile" } else { "" };
                write!(f, "zero{vol} {ty}, {memory}")
            }
            LMIRInstructionKind::StructAccess {
                struct_,
                field_index,
                field_offset,
                ..
            } => {
                write!(f, "{struct_}.[{field_index}] (+{field_offset})")
            }

            LMIRInstructionKind::BitCast { value } => {
                write!(f, "bitcast {value} -> {}", self.value_type)
            }
            LMIRInstructionKind::Int(op) => match op {
                IntIntrinsic::Unary { op, value } => write!(f, "{op} {value} [i]"),
                IntIntrinsic::Binary { op, lhs, rhs } => write!(f, "{lhs} {op} {rhs} [i]"),
                IntIntrinsic::Cast { value, sign_extend } => {
                    let kind = if *sign_extend { "sext" } else { "zext" };
                    write!(f, "int_cast.{kind} {value} -> {}", self.value_type)
                }
                IntIntrinsic::ToFloat { value, signed } => {
                    let kind = if *signed { "signed" } else { "unsigned" };
                    write!(f, "int_to_float.{kind} {value} -> {}", self.value_type)
                }
                IntIntrinsic::ToPtr { value, sign_extend } => {
                    let kind = if *sign_extend { "signed" } else { "unsigned" };
                    write!(f, "int_to_ptr.{kind} {value} -> {}", self.value_type)
                }
            },
            LMIRInstructionKind::Float(op) => match op {
                FloatIntrinsic::Unary { op, value } => write!(f, "{op} {value} [f]"),
                FloatIntrinsic::Binary { op, lhs, rhs } => write!(f, "{lhs} {op} {rhs} [f]"),
                FloatIntrinsic::Cast { value } => {
                    write!(f, "float_cast {value} -> {}", self.value_type)
                }
                FloatIntrinsic::ToInt { value, signed } => {
                    let kind = if *signed { "signed" } else { "unsigned" };
                    write!(f, "float_to_int.{kind} {value} -> {}", self.value_type)
                }
            },
            LMIRInstructionKind::Pointer(op) => match op {
                PtrIntrinsic::Strided {
                    op,
                    lhs,
                    rhs,
                    stride,
                } => write!(f, "{lhs} {op} {rhs} [ptr, {stride}b]"),
                PtrIntrinsic::Compare { op, lhs, rhs } => write!(f, "{lhs} {op} {rhs} [ptr]"),
                PtrIntrinsic::ToInt { ptr } => {
                    write!(f, "ptr_to_int {ptr} -> {}", self.value_type)
                }
            },
            LMIRInstructionKind::Return { value } => {
                write!(f, "return")?;

                if let Some(value) = value {
                    write!(f, " {value}")?;
                }

                Ok(())
            }
            LMIRInstructionKind::Branch {
                condition,
                true_target,
                false_target,
            } => {
                write!(f, "if {condition} goto {true_target} else {false_target}")
            }
            LMIRInstructionKind::Jump { target } => {
                write!(f, "jump {target}")
            }
            LMIRInstructionKind::JumpTable {
                value,
                targets,
                default,
            } => {
                write!(f, "jump_table {value} -> [")?;
                for (i, (key, target)) in targets.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{key} -> {target}")?;
                }
                write!(f, "] else {default}")
            }
            LMIRInstructionKind::IndirectJump { address, targets } => {
                write!(f, "jump *{address} [")?;
                for (i, target) in targets.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{target}")?;
                }
                write!(f, "]")
            }
            LMIRInstructionKind::DirectCall { func, args, .. } => {
                write!(f, "@{}(", func)?;
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                write!(f, ")")
            }
            LMIRInstructionKind::IndirectCall { func_ptr, args, .. } => {
                write!(f, "@(*{func_ptr})(")?;
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                write!(f, ")")
            }
            LMIRInstructionKind::VaStart { list, last } => {
                write!(f, "va_start({list}, {last})")
            }
            LMIRInstructionKind::VaEnd { list } => write!(f, "va_end({list})"),
            LMIRInstructionKind::VaArg { list, ty } => {
                write!(f, "va_arg({list}, {ty})")
            }
            LMIRInstructionKind::GetFunctionAddr { func: func_name } => {
                write!(f, "get_function_addr {func_name}")
            }
            LMIRInstructionKind::CompilerAssumption { condition } => {
                write!(f, "compiler_assumption {condition}")
            }
            LMIRInstructionKind::Assert { condition, message } => {
                write!(f, "assert {condition}, {message}")
            }
            LMIRInstructionKind::Trap => f.write_str("trap"),
            LMIRInstructionKind::Unreachable => f.write_str("unreachable"),
        }
    }
}

impl Display for TypeSize {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}b", usize::from(*self))
    }
}

impl Display for LMIRType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.kind)
    }
}

impl Display for LMIRIntegerType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match &self {
            LMIRIntegerType::I1 => write!(f, "i1"),
            LMIRIntegerType::I8 => write!(f, "i8"),
            LMIRIntegerType::I16 => write!(f, "i16"),
            LMIRIntegerType::I32 => write!(f, "i32"),
            LMIRIntegerType::I64 => write!(f, "i64"),
            LMIRIntegerType::I128 => write!(f, "i128"),
        }
    }
}

impl Display for LMIRFloatType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match &self {
            LMIRFloatType::F32 => write!(f, "f32"),
            LMIRFloatType::F64 => write!(f, "f64"),
        }
    }
}

impl Display for LMIRTypeKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match &self {
            LMIRTypeKind::Opaque { bytes } => write!(f, "opaque_{}", *bytes),

            LMIRTypeKind::Integer(ty) => write!(f, "{}", ty),
            LMIRTypeKind::Float(ty) => write!(f, "{}", ty),

            LMIRTypeKind::Pointer {
                nullable,
                noalias,
                dereferenceable,
                ..
            } => {
                if !*nullable {
                    write!(f, "nonnull ")?;
                }
                if *noalias {
                    write!(f, "noalias ")?;
                }

                write!(f, "ptr")?;

                if *dereferenceable > 0 {
                    write!(f, " (deref: {dereferenceable})")
                } else {
                    Ok(())
                }
            }

            LMIRTypeKind::Array { element, size } => {
                write!(f, "[{element}; {size}]")
            }
            LMIRTypeKind::Vector { element, count } => {
                write!(f, "<{count} x {element}>")
            }
            LMIRTypeKind::Struct { fields, .. } => {
                let fields = fields
                    .iter()
                    .map(|(_, ty)| format!("{ty}"))
                    .collect::<Vec<_>>()
                    .join(", ");

                write!(f, "struct {{ {fields} }}")
            }

            LMIRTypeKind::Void => write!(f, "()"),
        }
    }
}
