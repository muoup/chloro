use super::inst_num;
use crate::arithmetic::{generate_int_binop, generate_ptr_cmp, generate_ptr_strided};
use crate::log::{LLVMError, LLVMResult};
use crate::typing::bc_llvm_type;
use crate::{CodegenValue, FunctionState, GlobalState};
use chl_lmir::types::{LMIRType, LMIRTypeKind};
use chl_lmir::{
    FloatBinOp, FloatIntrinsic, FloatUnOp, IntIntrinsic, IntUnOp, LMIRFloatIntrinsic,
    LMIRIntIntrinsic, LMIRPtrIntrinsic, LMIRValue, PtrIntrinsic,
};
use chl_log::catalogue::backend as catalogue;
use inkwell::values::{AnyValue, AnyValueEnum};
use inkwell::{AddressSpace, FloatPredicate, IntPredicate};

pub(super) fn generate_ptr_intrinsic<'a, 'b>(
    global_state: &GlobalState<'a>,
    function_state: &FunctionState<'a, 'b>,
    intrinsic: &LMIRPtrIntrinsic,
    target_type: &LMIRType,
) -> LLVMResult<CodegenValue<'a>> {
    match intrinsic {
        PtrIntrinsic::Strided {
            op,
            lhs,
            rhs,
            stride,
        } => {
            let left = function_state.get_value(lhs)?.get_value()?;
            let right = function_state.get_value(rhs)?.get_value()?;
            generate_ptr_strided(global_state, function_state, *stride as u64, left, right, *op)
        }
        PtrIntrinsic::Compare { op, lhs, rhs } => {
            let left = function_state.get_value(lhs)?.get_value()?;
            let right = function_state.get_value(rhs)?.get_value()?;
            generate_ptr_cmp(function_state, left, right, *op)
        }
        PtrIntrinsic::ToInt { ptr } => {
            let value = function_state
                .get_value(ptr)?
                .get_value()?
                .into_pointer_value();
            let target = bc_llvm_type(global_state.context, target_type)?.into_int_type();
            let value = function_state
                .builder
                .build_ptr_to_int(value, target, inst_num().as_str())
                .map_err(LLVMError::from_error)?;
            Ok(CodegenValue::Value(value.as_any_value_enum()))
        }
    }
}

pub(super) fn generate_int_intrinsic<'a, 'b>(
    global_state: &GlobalState<'a>,
    function_state: &FunctionState<'a, 'b>,
    intrinsic: &LMIRIntIntrinsic,
    target_type: &LMIRType,
) -> LLVMResult<CodegenValue<'a>> {
    match intrinsic {
        IntIntrinsic::Unary { op, value } => {
            let value = function_state
                .get_value(value)?
                .get_value()?
                .into_int_value();
            Ok(CodegenValue::Value(match op {
                IntUnOp::INT_NEG => function_state
                    .builder
                    .build_int_neg(value, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum(),
                IntUnOp::INT_BNOT => function_state
                    .builder
                    .build_not(value, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum(),
                IntUnOp::INT_LNOT => function_state
                    .builder
                    .build_int_compare(
                        IntPredicate::EQ,
                        value,
                        value.get_type().const_int(0, false),
                        inst_num().as_str(),
                    )
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum(),
            }))
        }
        IntIntrinsic::Binary { op, lhs, rhs } => {
            let left = function_state
                .get_value(lhs)?
                .get_value()?
                .into_int_value();
            let right = function_state
                .get_value(rhs)?
                .get_value()?
                .into_int_value();
            generate_int_binop(function_state, left, right, *op)
        }
        IntIntrinsic::Cast { value, sign_extend } => {
            let value = function_state
                .get_value(value)?
                .get_value()?
                .into_int_value();
            let target = bc_llvm_type(global_state.context, target_type)?.into_int_type();
            let from_bits = value.get_type().get_bit_width();
            let to_bits = target.get_bit_width();
            let result = if from_bits < to_bits {
                if *sign_extend {
                    function_state
                        .builder
                        .build_int_s_extend(value, target, inst_num().as_str())
                        .map_err(LLVMError::from_error)?
                } else {
                    function_state
                        .builder
                        .build_int_z_extend(value, target, inst_num().as_str())
                        .map_err(LLVMError::from_error)?
                }
            } else if from_bits > to_bits {
                function_state
                    .builder
                    .build_int_truncate(value, target, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
            } else {
                value
            };
            Ok(CodegenValue::Value(result.as_any_value_enum()))
        }
        IntIntrinsic::ToFloat { value, signed } => {
            let value = function_state
                .get_value(value)?
                .get_value()?
                .into_int_value();
            let target = bc_llvm_type(global_state.context, target_type)?.into_float_type();
            let value = if *signed {
                function_state
                    .builder
                    .build_signed_int_to_float(value, target, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
            } else {
                function_state
                    .builder
                    .build_unsigned_int_to_float(value, target, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
            };
            Ok(CodegenValue::Value(value.as_any_value_enum()))
        }
        IntIntrinsic::ToPtr { value, .. } => {
            let value = function_state
                .get_value(value)?
                .get_value()?
                .into_int_value();
            let value = function_state
                .builder
                .build_int_to_ptr(
                    value,
                    global_state.context.ptr_type(AddressSpace::from(0)),
                    inst_num().as_str(),
                )
                .map_err(LLVMError::from_error)?;
            Ok(CodegenValue::Value(value.as_any_value_enum()))
        }
    }
}

pub(super) fn generate_float_intrinsic<'a, 'b>(
    global_state: &GlobalState<'a>,
    function_state: &FunctionState<'a, 'b>,
    intrinsic: &LMIRFloatIntrinsic,
    target_type: &LMIRType,
) -> LLVMResult<CodegenValue<'a>> {
    match intrinsic {
        FloatIntrinsic::Unary { op, value } => {
            let value = function_state
                .get_value(value)?
                .get_value()?
                .into_float_value();
            Ok(CodegenValue::Value(match op {
                FloatUnOp::FLOAT_NEG => function_state
                    .builder
                    .build_float_neg(value, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum(),
            }))
        }
        FloatIntrinsic::Binary { op, lhs, rhs } => {
            let left = function_state
                .get_value(lhs)?
                .get_value()?
                .into_float_value();
            let right = function_state
                .get_value(rhs)?
                .get_value()?
                .into_float_value();
            Ok(CodegenValue::Value(match op {
                FloatBinOp::FLOAT_ADD => function_state
                    .builder
                    .build_float_add(left, right, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum(),
                FloatBinOp::FLOAT_SUB => function_state
                    .builder
                    .build_float_sub(left, right, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum(),
                FloatBinOp::FLOAT_MUL => function_state
                    .builder
                    .build_float_mul(left, right, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum(),
                FloatBinOp::FLOAT_DIV => function_state
                    .builder
                    .build_float_div(left, right, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum(),
                FloatBinOp::FLOAT_EQ
                | FloatBinOp::FLOAT_NEQ
                | FloatBinOp::FLOAT_LT
                | FloatBinOp::FLOAT_LE
                | FloatBinOp::FLOAT_GT
                | FloatBinOp::FLOAT_GEQ => {
                    let predicate = match op {
                        FloatBinOp::FLOAT_EQ => FloatPredicate::OEQ,
                        FloatBinOp::FLOAT_NEQ => FloatPredicate::UNE,
                        FloatBinOp::FLOAT_LT => FloatPredicate::OLT,
                        FloatBinOp::FLOAT_LE => FloatPredicate::OLE,
                        FloatBinOp::FLOAT_GT => FloatPredicate::OGT,
                        FloatBinOp::FLOAT_GEQ => FloatPredicate::OGE,
                        _ => unreachable!(),
                    };
                    function_state
                        .builder
                        .build_float_compare(predicate, left, right, inst_num().as_str())
                        .map_err(LLVMError::from_error)?
                        .as_any_value_enum()
                }
            }))
        }
        FloatIntrinsic::Cast { value } => {
            let value = function_state
                .get_value(value)?
                .get_value()?
                .into_float_value();
            let target = bc_llvm_type(global_state.context, target_type)?.into_float_type();
            let value = function_state
                .builder
                .build_float_cast(value, target, inst_num().as_str())
                .map_err(LLVMError::from_error)?;
            Ok(CodegenValue::Value(value.as_any_value_enum()))
        }
        FloatIntrinsic::ToInt { value, signed } => {
            let value = function_state
                .get_value(value)?
                .get_value()?
                .into_float_value();
            let target = bc_llvm_type(global_state.context, target_type)?.into_int_type();
            let value = if *signed {
                function_state
                    .builder
                    .build_float_to_signed_int(value, target, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
            } else {
                function_state
                    .builder
                    .build_float_to_unsigned_int(value, target, inst_num().as_str())
                    .map_err(LLVMError::from_error)?
            };
            Ok(CodegenValue::Value(value.as_any_value_enum()))
        }
    }
}

pub(super) fn generate_bit_cast<'a, 'b>(
    global_state: &GlobalState<'a>,
    function_state: &FunctionState<'a, 'b>,
    value: &LMIRValue,
    target_type: &LMIRType,
) -> LLVMResult<CodegenValue<'a>> {
    let value = match function_state.get_value(value)?.get_value()? {
        AnyValueEnum::FunctionValue(function) => {
            function.as_global_value().as_pointer_value().as_any_value_enum()
        }
        value => value,
    };

    match (value, &target_type.kind) {
        (AnyValueEnum::PointerValue(_), LMIRTypeKind::Pointer { .. }) => {
            Ok(CodegenValue::Value(value))
        }
        (AnyValueEnum::IntValue(int), LMIRTypeKind::Integer(_)) => {
            let target = bc_llvm_type(global_state.context, target_type)?.into_int_type();
            if int.get_type().get_bit_width() != target.get_bit_width() {
                return Err(LLVMError::new(
                    &catalogue::ENTITY_REQUIREMENT,
                    (
                        "bitcast".into(),
                        "an operand the same size as its target".into(),
                        Some(format!("{} -> {}", int.get_type(), target)),
                    ),
                ));
            }
            Ok(CodegenValue::Value(value))
        }
        (
            AnyValueEnum::IntValue(_) | AnyValueEnum::FloatValue(_),
            LMIRTypeKind::Integer(_) | LMIRTypeKind::Float(_),
        ) => unreachable!("integer <-> float bitcasts are never produced by the typechecker"),
        (value, _) => Err(LLVMError::new(
            &catalogue::ENTITY_REQUIREMENT,
            (
                "bitcast".into(),
                "a pointer -> pointer or integer -> integer operand".into(),
                Some(format!("{:?} -> {:?}", value.get_type(), target_type.kind)),
            ),
        )),
    }
}
