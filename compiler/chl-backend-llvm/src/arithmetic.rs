use crate::log::{LLVMError, LLVMResult};
use crate::{CodegenValue, FunctionState, GlobalState};
use chl_lmir::{IntBinOp, PtrCmpOp, StridedPtrOp};
use inkwell::IntPredicate;
use inkwell::values::{AnyValue, AnyValueEnum, IntValue};

pub(crate) fn generate_ptr_strided<'a, 'b>(
    global_state: &GlobalState<'a>,
    function_state: &FunctionState<'a, 'b>,
    stride: u64,
    left_value: AnyValueEnum<'a>,
    right_value: AnyValueEnum<'a>,
    op: StridedPtrOp,
) -> LLVMResult<CodegenValue<'a>> {
    let name = crate::instruction::inst_num();
    Ok(CodegenValue::Value(match op {
        StridedPtrOp::PTR_ADD => unsafe {
            let i8_type = global_state.context.i8_type();
            let right = right_value.into_int_value();
            let scaled = function_state
                .builder
                .build_int_mul(
                    right,
                    right.get_type().const_int(stride, false),
                    crate::instruction::inst_num().as_str(),
                )
                .map_err(LLVMError::from_error)?;
            function_state
                .builder
                .build_in_bounds_gep(i8_type, left_value.into_pointer_value(), &[scaled], &name)
                .map_err(LLVMError::from_error)?
                .as_any_value_enum()
        },
        StridedPtrOp::PTR_SUB => unsafe {
            let right = right_value.into_int_value();
            let negative = function_state
                .builder
                .build_int_neg(right, crate::instruction::inst_num().as_str())
                .map_err(LLVMError::from_error)?;
            let scaled = function_state
                .builder
                .build_int_mul(
                    negative,
                    negative.get_type().const_int(stride, false),
                    crate::instruction::inst_num().as_str(),
                )
                .map_err(LLVMError::from_error)?;
            function_state
                .builder
                .build_in_bounds_gep(
                    global_state.context.i8_type(),
                    left_value.into_pointer_value(),
                    &[scaled],
                    &name,
                )
                .map_err(LLVMError::from_error)?
                .as_any_value_enum()
        },
        StridedPtrOp::PTR_DIFF => {
            let pointer_int_type = global_state.pointer_int_type;
            let left = function_state
                .builder
                .build_ptr_to_int(
                    left_value.into_pointer_value(),
                    pointer_int_type,
                    crate::instruction::inst_num().as_str(),
                )
                .map_err(LLVMError::from_error)?;
            let right = function_state
                .builder
                .build_ptr_to_int(
                    right_value.into_pointer_value(),
                    pointer_int_type,
                    crate::instruction::inst_num().as_str(),
                )
                .map_err(LLVMError::from_error)?;
            let byte_difference = function_state
                .builder
                .build_int_sub(left, right, crate::instruction::inst_num().as_str())
                .map_err(LLVMError::from_error)?;

            if stride > 1 {
                function_state
                    .builder
                    .build_int_exact_signed_div(
                        byte_difference,
                        pointer_int_type.const_int(stride, false),
                        &name,
                    )
                    .map_err(LLVMError::from_error)?
                    .as_any_value_enum()
            } else {
                byte_difference.as_any_value_enum()
            }
        }
    }))
}

pub(crate) fn generate_ptr_cmp<'a, 'b>(
    function_state: &FunctionState<'a, 'b>,
    left_value: AnyValueEnum<'a>,
    right_value: AnyValueEnum<'a>,
    op: PtrCmpOp,
) -> LLVMResult<CodegenValue<'a>> {
    let predicate = match op {
        PtrCmpOp::PTR_EQ => IntPredicate::EQ,
        PtrCmpOp::PTR_NEQ => IntPredicate::NE,
        PtrCmpOp::PTR_LT => IntPredicate::ULT,
        PtrCmpOp::PTR_LEQ => IntPredicate::ULE,
        PtrCmpOp::PTR_GT => IntPredicate::UGT,
        PtrCmpOp::PTR_GEQ => IntPredicate::UGE,
    };
    let value = function_state
        .builder
        .build_int_compare(
            predicate,
            left_value.into_pointer_value(),
            right_value.into_pointer_value(),
            crate::instruction::inst_num().as_str(),
        )
        .map_err(LLVMError::from_error)?
        .as_any_value_enum();
    Ok(CodegenValue::Value(value))
}

pub(crate) fn generate_int_binop<'a, 'b>(
    function_state: &FunctionState<'a, 'b>,
    left_value: IntValue<'a>,
    right_value: IntValue<'a>,
    op: IntBinOp,
) -> LLVMResult<CodegenValue<'a>> {
    let name = crate::instruction::inst_num();
    let cmp = |predicate| {
        function_state
            .builder
            .build_int_compare(predicate, left_value, right_value, &name)
            .map_err(LLVMError::from_error)
            .map(|value| value.as_any_value_enum())
    };
    let inst_return = match op {
        IntBinOp::INT_ADD => function_state
            .builder
            .build_int_add(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_SUB => function_state
            .builder
            .build_int_sub(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_SMUL => function_state
            .builder
            .build_int_nsw_mul(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_UMUL => function_state
            .builder
            .build_int_mul(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_SDIV => function_state
            .builder
            .build_int_signed_div(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_UDIV => function_state
            .builder
            .build_int_unsigned_div(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_SMOD => function_state
            .builder
            .build_int_signed_rem(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_UMOD => function_state
            .builder
            .build_int_unsigned_rem(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_ARSHIFT => function_state
            .builder
            .build_right_shift(left_value, right_value, true, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_LRSHIFT => function_state
            .builder
            .build_right_shift(left_value, right_value, false, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_LSHIFT => function_state
            .builder
            .build_left_shift(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_BAND => function_state
            .builder
            .build_and(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_BOR => function_state
            .builder
            .build_or(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_BXOR => function_state
            .builder
            .build_xor(left_value, right_value, &name)
            .map_err(LLVMError::from_error)?
            .as_any_value_enum(),
        IntBinOp::INT_EQ => cmp(IntPredicate::EQ)?,
        IntBinOp::INT_NEQ => cmp(IntPredicate::NE)?,
        IntBinOp::INT_SLT => cmp(IntPredicate::SLT)?,
        IntBinOp::INT_SLE => cmp(IntPredicate::SLE)?,
        IntBinOp::INT_SGT => cmp(IntPredicate::SGT)?,
        IntBinOp::INT_SGE => cmp(IntPredicate::SGE)?,
        IntBinOp::INT_ULT => cmp(IntPredicate::ULT)?,
        IntBinOp::INT_ULE => cmp(IntPredicate::ULE)?,
        IntBinOp::INT_UGT => cmp(IntPredicate::UGT)?,
        IntBinOp::INT_UGE => cmp(IntPredicate::UGE)?,
    };

    Ok(CodegenValue::Value(inst_return))
}
