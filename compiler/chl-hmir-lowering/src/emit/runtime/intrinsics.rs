use chl_hmir::ty::{HMIRTypeID, context::HMIRTypeContext};
use chl_log::{CHLResult, catalogue::typecheck};
use chl_mir::{
    FloatBinOp, FloatUnOp, IntBinOp, IntUnOp, MIRAggregateIntrinsic, MIRFloatIntrinsic,
    MIRIntIntrinsic, MIRInternalIntrinsic, MIRIntrinsic, MIRPtrIntrinsic, MIRTarget,
    MIRVAIntrinsic, MIRValue, PtrCmpOp, StridedPtrOp,
};
use chl_tokens::TokenRange;

use crate::{
    emit::{
        op::{
            AggregateOp, FloatBinaryOp, FloatOp, IntBinaryOp, IntOp, IntUnaryOp, InternalOp,
            PointerCompareOp, PointerOffsetOp, PointerOp, VAOp,
        },
        runtime::{self, storage},
    },
    env::function::{LocalLoweringContext, memory::layout},
    log::hmir_error,
    lower::types::lower_type,
    value::{HMIRValue, immediate::HMIRImmValue},
};

type Operands = (MIRTarget, MIRValue, MIRValue);

// An aggregate operand is its storage, so one held behind a reference is read where it is used
fn aggregate_operand(
    context: &mut LocalLoweringContext,
    value: &HMIRValue,
    span: &TokenRange,
) -> CHLResult<MIRValue> {
    match context.env().is_reference(value.ty()) {
        true => storage::contents(context, value, span),
        false => runtime::value(context, value, span),
    }
}

fn emit(
    context: &mut LocalLoweringContext,
    intrinsic: impl Into<MIRIntrinsic>,
    result: HMIRValue,
    span: &TokenRange,
) -> CHLResult<HMIRValue> {
    context.runtime_mut().emit_intrinsic(intrinsic, span.clone());
    Ok(result)
}

fn binary(
    context: &mut LocalLoweringContext,
    lhs: &HMIRValue,
    rhs: &HMIRValue,
    result: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<(Operands, HMIRValue)> {
    let lhs = runtime::value(context, lhs, span)?;
    let rhs = runtime::value(context, rhs, span)?;
    let (out, result) = runtime::output(context, result, span)?;
    Ok(((out, lhs, rhs), result))
}

fn unary(
    context: &mut LocalLoweringContext,
    value: &HMIRValue,
    result: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<(MIRTarget, MIRValue, HMIRValue)> {
    let value = runtime::value(context, value, span)?;
    let (out, result) = runtime::output(context, result, span)?;
    Ok((out, value, result))
}

pub fn int(
    context: &mut LocalLoweringContext,
    intrinsic: &IntOp,
    result: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<HMIRValue> {
    if !context.runtime().is_emitting() {
        return Ok(HMIRValue::new(
            result,
            runtime::register(context, result, span)?,
        ));
    }
    let (instruction, output) = match intrinsic {
        IntOp::Binary { op, lhs, rhs } => {
            let ((out, lhs, rhs), output) = binary(context, lhs, rhs, result, span)?;
            let op = match op {
                IntBinaryOp::Add => IntBinOp::INT_ADD,
                IntBinaryOp::Sub => IntBinOp::INT_SUB,
                IntBinaryOp::UMul => IntBinOp::INT_UMUL,
                IntBinaryOp::SMul => IntBinOp::INT_SMUL,
                IntBinaryOp::UDiv => IntBinOp::INT_UDIV,
                IntBinaryOp::SDiv => IntBinOp::INT_SDIV,
                IntBinaryOp::UMod => IntBinOp::INT_UMOD,
                IntBinaryOp::SMod => IntBinOp::INT_SMOD,
                IntBinaryOp::Eq => IntBinOp::INT_EQ,
                IntBinaryOp::Neq => IntBinOp::INT_NEQ,
                IntBinaryOp::ULt => IntBinOp::INT_ULT,
                IntBinaryOp::SLt => IntBinOp::INT_SLT,
                IntBinaryOp::ULe => IntBinOp::INT_ULE,
                IntBinaryOp::SLe => IntBinOp::INT_SLE,
                IntBinaryOp::UGt => IntBinOp::INT_UGT,
                IntBinaryOp::SGt => IntBinOp::INT_SGT,
                IntBinaryOp::UGe => IntBinOp::INT_UGE,
                IntBinaryOp::SGe => IntBinOp::INT_SGE,
                IntBinaryOp::BAnd => IntBinOp::INT_BAND,
                IntBinaryOp::BOr => IntBinOp::INT_BOR,
                IntBinaryOp::BXor => IntBinOp::INT_BXOR,
                IntBinaryOp::LShift => IntBinOp::INT_LSHIFT,
                IntBinaryOp::ARShift => IntBinOp::INT_ARSHIFT,
                IntBinaryOp::LRShift => IntBinOp::INT_LRSHIFT,
            };
            (
                MIRIntrinsic::Int {
                    out,
                    op: MIRIntIntrinsic::Binary { op, lhs, rhs },
                },
                output,
            )
        }
        IntOp::Unary { op, value } => {
            let (out, value, output) = unary(context, value, result, span)?;
            let op = match op {
                IntUnaryOp::Neg => IntUnOp::INT_NEG,
                IntUnaryOp::LNot => IntUnOp::INT_LNOT,
                IntUnaryOp::BNot => IntUnOp::INT_BNOT,
            };
            (
                MIRIntrinsic::Int {
                    out,
                    op: MIRIntIntrinsic::Unary { op, value },
                },
                output,
            )
        }
        IntOp::ToFloat { value, signed, .. } => {
            let (out, value, output) = unary(context, value, result, span)?;
            (
                MIRIntrinsic::Int {
                    out,
                    op: MIRIntIntrinsic::ToFloat {
                        value,
                        signed: *signed,
                    },
                },
                output,
            )
        }
        IntOp::Cast { value, sign_extend } => {
            let (out, value, output) = unary(context, value, result, span)?;
            (
                MIRIntrinsic::Int {
                    out,
                    op: MIRIntIntrinsic::Cast {
                        value,
                        sign_extend: *sign_extend,
                    },
                },
                output,
            )
        }
        IntOp::ToPtr { value, sign_extend } => {
            let (out, value, output) = unary(context, value, result, span)?;
            (
                MIRIntrinsic::Int {
                    out,
                    op: MIRIntIntrinsic::ToPtr {
                        value,
                        sign_extend: *sign_extend,
                    },
                },
                output,
            )
        }
    };
    emit(context, instruction, output, span)
}

pub fn float(
    context: &mut LocalLoweringContext,
    intrinsic: &FloatOp,
    result: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<HMIRValue> {
    if !context.runtime().is_emitting() {
        return Ok(HMIRValue::new(
            result,
            runtime::register(context, result, span)?,
        ));
    }
    let (instruction, output) = match intrinsic {
        FloatOp::Binary { op, lhs, rhs } => {
            let ((out, lhs, rhs), output) = binary(context, lhs, rhs, result, span)?;
            let op = match op {
                FloatBinaryOp::Add => FloatBinOp::FLOAT_ADD,
                FloatBinaryOp::Sub => FloatBinOp::FLOAT_SUB,
                FloatBinaryOp::Mul => FloatBinOp::FLOAT_MUL,
                FloatBinaryOp::Div => FloatBinOp::FLOAT_DIV,
                FloatBinaryOp::Eq => FloatBinOp::FLOAT_EQ,
                FloatBinaryOp::Neq => FloatBinOp::FLOAT_NEQ,
                FloatBinaryOp::Lt => FloatBinOp::FLOAT_LT,
                FloatBinaryOp::Le => FloatBinOp::FLOAT_LE,
                FloatBinaryOp::Gt => FloatBinOp::FLOAT_GT,
                FloatBinaryOp::Geq => FloatBinOp::FLOAT_GEQ,
            };
            (
                MIRIntrinsic::Float {
                    out,
                    op: MIRFloatIntrinsic::Binary { op, lhs, rhs },
                },
                output,
            )
        }
        FloatOp::Neg { value } => {
            let (out, value, output) = unary(context, value, result, span)?;
            (
                MIRIntrinsic::Float {
                    out,
                    op: MIRFloatIntrinsic::Unary {
                        op: FloatUnOp::FLOAT_NEG,
                        value,
                    },
                },
                output,
            )
        }
        FloatOp::ToInt { value, signed, .. } => {
            let (out, value, output) = unary(context, value, result, span)?;
            (
                MIRIntrinsic::Float {
                    out,
                    op: MIRFloatIntrinsic::ToInt {
                        value,
                        signed: *signed,
                    },
                },
                output,
            )
        }
        FloatOp::Cast { value } => {
            let (out, value, output) = unary(context, value, result, span)?;
            (
                MIRIntrinsic::Float {
                    out,
                    op: MIRFloatIntrinsic::Cast { value },
                },
                output,
            )
        }
    };
    emit(context, instruction, output, span)
}

// Offsets are counted in bytes
pub fn pointer(
    context: &mut LocalLoweringContext,
    intrinsic: &PointerOp,
    result: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<HMIRValue> {
    if !context.runtime().is_emitting() {
        if let PointerOp::Diff { element, .. } = intrinsic {
            let stride = layout(context.env_mut(), *element, span)?.size();
            if stride == 0 {
                let subject = ("a zero-sized element".into(), "pointer subtraction".into());
                return Err(hmir_error(span, &typecheck::INVALID_CONTEXT, subject));
            }
        }
        return Ok(HMIRValue::new(
            result,
            runtime::register(context, result, span)?,
        ));
    }
    let (instruction, output) = match intrinsic {
        PointerOp::ToInt { ptr } => {
            let ptr = runtime::value(context, ptr, span)?;
            let (out, output) = runtime::output(context, result, span)?;
            (
                MIRIntrinsic::Pointer {
                    out,
                    op: MIRPtrIntrinsic::ToInt { ptr },
                },
                output,
            )
        }
        PointerOp::Offset { op, ptr, offset } => {
            let ((out, lhs, rhs), output) = binary(context, ptr, offset, result, span)?;
            let op = match op {
                PointerOffsetOp::Add => StridedPtrOp::PTR_ADD,
                PointerOffsetOp::Sub => StridedPtrOp::PTR_SUB,
            };
            (
                MIRIntrinsic::Pointer {
                    out,
                    op: MIRPtrIntrinsic::Strided {
                        op,
                        lhs,
                        rhs,
                        stride: 1,
                    },
                },
                output,
            )
        }
        PointerOp::Diff { lhs, rhs, element } => {
            let stride = layout(context.env_mut(), *element, span)?.size();
            if stride == 0 {
                let subject = ("a zero-sized element".into(), "pointer subtraction".into());
                return Err(hmir_error(span, &typecheck::INVALID_CONTEXT, subject));
            }
            let ((out, lhs, rhs), output) = binary(context, lhs, rhs, result, span)?;
            (
                MIRIntrinsic::Pointer {
                    out,
                    op: MIRPtrIntrinsic::Strided {
                        op: StridedPtrOp::PTR_DIFF,
                        lhs,
                        rhs,
                        stride,
                    },
                },
                output,
            )
        }
        PointerOp::Compare { op, lhs, rhs } => {
            let ((out, lhs, rhs), output) = binary(context, lhs, rhs, result, span)?;
            let op = match op {
                PointerCompareOp::Eq => PtrCmpOp::PTR_EQ,
                PointerCompareOp::Neq => PtrCmpOp::PTR_NEQ,
                PointerCompareOp::Lt => PtrCmpOp::PTR_LT,
                PointerCompareOp::Leq => PtrCmpOp::PTR_LEQ,
                PointerCompareOp::Gt => PtrCmpOp::PTR_GT,
                PointerCompareOp::Geq => PtrCmpOp::PTR_GEQ,
            };
            (
                MIRIntrinsic::Pointer {
                    out,
                    op: MIRPtrIntrinsic::Compare { op, lhs, rhs },
                },
                output,
            )
        }
    };
    emit(context, instruction, output, span)
}

// Projections take a reference to the aggregate and produce a reference to the projected member
pub fn aggregate(
    context: &mut LocalLoweringContext,
    intrinsic: &AggregateOp,
    result: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<HMIRValue> {
    if !context.runtime().is_emitting() {
        return Ok(HMIRValue::new(
            result,
            runtime::register(context, result, span)?,
        ));
    }
    let (instruction, output) = match intrinsic {
        AggregateOp::SumIndex { value, sum } => {
            let sum_ty = lower_type(context.env_mut(), *sum, span)?;
            let value = aggregate_operand(context, value, span)?;
            let (out, output) = runtime::output(context, result, span)?;
            (MIRAggregateIntrinsic::SumIndex { out, value, sum_ty }, output)
        }
        AggregateOp::SumVariant {
            value,
            variant,
            sum,
        } => {
            let sum_ty = lower_type(context.env_mut(), *sum, span)?;
            let base = aggregate_operand(context, value, span)?;
            let (out, output) = runtime::output(context, result, span)?;
            let instruction = MIRAggregateIntrinsic::SumVariant {
                out,
                base,
                variant: *variant,
                sum_ty,
            };
            (instruction, output)
        }
        AggregateOp::Init { ty, fields } => {
            let ty = lower_type(context.env_mut(), *ty, span)?;
            let fields = fields
                .iter()
                .map(|(index, value)| Ok((*index, runtime::value(context, value, span)?)))
                .collect::<CHLResult<_>>()?;
            let (out, output) = runtime::output(context, result, span)?;
            (MIRAggregateIntrinsic::AggregateInit { out, ty, fields }, output)
        }
        AggregateOp::StructField {
            base,
            field,
            aggregate,
        } => {
            let struct_ty = lower_type(context.env_mut(), *aggregate, span)?;
            let base = aggregate_operand(context, base, span)?;
            let (out, output) = runtime::output(context, result, span)?;
            let instruction = MIRAggregateIntrinsic::StructField {
                out,
                base,
                field: *field,
                struct_ty,
            };
            (instruction, output)
        }
    };
    emit(context, instruction, output, span)
}

pub fn internal(
    context: &mut LocalLoweringContext,
    intrinsic: &InternalOp,
    result: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<HMIRValue> {
    let unit = HMIRValue::new(result, HMIRImmValue::Unit);
    if !context.runtime().is_emitting() {
        return match intrinsic {
            InternalOp::Bitcast { .. } => Ok(HMIRValue::new(
                result,
                runtime::register(context, result, span)?,
            )),
            InternalOp::Trap => {
                context.runtime_mut().terminate();
                Ok(unit)
            }
            InternalOp::Assert { .. } | InternalOp::Assume { .. } => Ok(unit),
        };
    }
    match intrinsic {
        InternalOp::Bitcast { value, target } => {
            let target_ty = lower_type(context.env_mut(), *target, span)?;
            let value = runtime::value(context, value, span)?;
            let (out, output) = runtime::output(context, result, span)?;
            let instruction = MIRInternalIntrinsic::Bitcast {
                out,
                value,
                target_ty,
            };
            emit(context, instruction, output, span)
        }
        InternalOp::Assert { condition, message } => {
            let condition = runtime::value(context, condition, span)?;
            let message = message.clone();
            emit(context, MIRInternalIntrinsic::Assert { condition, message }, unit, span)
        }
        InternalOp::Assume { condition } => {
            let condition = runtime::value(context, condition, span)?;
            emit(context, MIRInternalIntrinsic::Assume { condition }, unit, span)
        }
        InternalOp::Trap => emit(context, MIRInternalIntrinsic::Trap, unit, span),
    }
}

pub fn va(
    context: &mut LocalLoweringContext,
    intrinsic: &VAOp,
    result: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<HMIRValue> {
    let unit = HMIRValue::new(result, HMIRImmValue::Unit);
    if !context.runtime().is_emitting() {
        return match intrinsic {
            VAOp::Start { .. } | VAOp::End { .. } => Ok(unit),
            VAOp::Arg { .. } => Ok(HMIRValue::new(
                result,
                runtime::register(context, result, span)?,
            )),
        };
    }
    match intrinsic {
        VAOp::Start { list, last } => {
            let list = runtime::value(context, list, span)?;
            let last = runtime::value(context, last, span)?;
            emit(context, MIRVAIntrinsic::VaStart { list, last }, unit, span)
        }
        VAOp::End { list } => {
            let list = runtime::value(context, list, span)?;
            emit(context, MIRVAIntrinsic::VaEnd { list }, unit, span)
        }
        VAOp::Arg { list, ty } => {
            let list = runtime::value(context, list, span)?;
            let ty = lower_type(context.env_mut(), *ty, span)?;
            let (out, output) = runtime::output(context, result, span)?;
            emit(context, MIRVAIntrinsic::VaArg { out, list, ty }, output, span)
        }
    }
}
