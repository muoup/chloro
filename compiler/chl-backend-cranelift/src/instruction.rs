use crate::inst_calling::{
    get_func_ref, get_method_return, prepare_function_sig, prepare_method_call, prepare_parameters,
};
use crate::log::raw;
use crate::routines::get_function;
use crate::value_type::get_cranelift_type;
use crate::varargs;
use crate::{CodegenValue, FunctionState};
use cranelift::codegen::ir;
use cranelift::codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift::codegen::ir::stackslot::StackSize;
use cranelift::frontend::Switch;
use cranelift::prelude::{InstBuilder, MemFlagsData, StackSlotData, StackSlotKind};
use cranelift_module::Module;
use chl_lmir::compiler_functions::ASSERTION;
use chl_lmir::types::LMIRType;
use chl_lmir::{
    FloatBinOp, FloatIntrinsic, FloatUnOp, IntBinOp, IntIntrinsic, IntUnOp, LMIRBlockTarget,
    LMIRInstruction, LMIRInstructionKind, LMIRReturnABI, PtrCmpOp, PtrIntrinsic, StridedPtrOp,
};
use chl_log::catalogue::backend::*;
use chl_log::error::CHLRawResult;

fn block_arguments(
    context: &mut FunctionState,
    target: &LMIRBlockTarget,
) -> CHLRawResult<Vec<ir::BlockArg>> {
    target
        .args
        .iter()
        .map(|argument| {
            context
                .get_value(argument)
                .map(|value| ir::BlockArg::Value(value.as_value()))
        })
        .collect()
}

fn assert_fail_block(context: &mut FunctionState, block: ir::Block) -> CHLRawResult<()> {
    context.builder.switch_to_block(block);
    let message = context.builder.block_params(block)[0];
    let symbol = ASSERTION.symbol_name();
    let (_, function) = context.get_function(&symbol).ok_or_else(|| {
        raw(
            &MISSING_ENTITY,
            (format!("function '{symbol}'"), "Cranelift module".into()),
        )
    })?;
    let condition = context
        .builder
        .ins()
        .iconst(get_cranelift_type(&LMIRType::bool())?, 0);
    context.builder.ins().call(function, &[condition, message]);
    context.builder.ins().trap(ir::TrapCode::unwrap_user(1));
    Ok(())
}

fn load_return_slots(
    context: &mut FunctionState,
    target: cranelift::prelude::Value,
) -> CHLRawResult<Vec<cranelift::prelude::Value>> {
    let LMIRReturnABI::Direct { slots } = &context.signature.return_abi else {
        return Ok(vec![target]);
    };

    let mut values = Vec::new();
    for slot in slots.clone() {
        values.push(context.builder.ins().load(
            get_cranelift_type(&slot.ty)?,
            MemFlagsData::new(),
            target,
            slot.offset as i32,
        ));
    }
    Ok(values)
}

pub(crate) fn codegen_instruction(
    context: &mut FunctionState,
    instruction: &LMIRInstruction,
) -> CHLRawResult<CodegenValue> {
    Ok(match &instruction.kind {
        LMIRInstructionKind::Alias { value } => context.get_value(value)?,

        LMIRInstructionKind::Allocate { ty, alignment } => {
            if *alignment > 16 {
                return Err(raw(
                    &UNSUPPORTED_FEATURE,
                    (
                        format!("stack alignment of {alignment} bytes (max 16)"),
                        "Cranelift lowering".into(),
                    ),
                ));
            }
            let size = StackSize::try_from(usize::from(ty.size())).map_err(|_| {
                raw(
                    &UNSUPPORTED_FEATURE,
                    (
                        format!("stack allocation of {} bytes", usize::from(ty.size())),
                        "Cranelift lowering".into(),
                    ),
                )
            })?;
            let slot = context.builder.create_sized_stack_slot(StackSlotData::new(
                StackSlotKind::ExplicitSlot,
                size,
                alignment.ilog2() as u8,
            ));

            CodegenValue::Value(
                context
                    .builder
                    .ins()
                    .stack_addr(context.pointer_type, slot, 0),
            )
        }

        LMIRInstructionKind::DirectCall {
            func,
            args,
            method_sig,
        } => {
            let id = get_function(context, func.as_str(), method_sig)?;
            let params = prepare_parameters(context, args)?;
            let fn_ref = get_func_ref(context, id, method_sig, params.as_slice())?;
            let inst = context.builder.ins().call(fn_ref, params.as_slice());

            get_method_return(context, method_sig, inst)
        }

        LMIRInstructionKind::IndirectCall {
            func_ptr,
            args,
            method_sig,
        } => {
            let (val, mut params) = prepare_method_call(context, func_ptr, args)?;
            let mut sig = prepare_function_sig(context.object_module, method_sig)?;

            for arg in &params[method_sig.expanded_param_count()..] {
                let arg_type = context.builder.func.dfg.value_type(*arg);
                sig.params.push(ir::AbiParam::new(arg_type));
            }

            let inst = if method_sig.var_args && varargs::needs_sysv_al_stub(context.object_module)
            {
                let layout = varargs::SysVArgLayout::of(&sig.params);
                sig.params.push(ir::AbiParam::new(context.pointer_type));
                params.push(val.as_value());
                let stub_id = varargs::indirect_stub(context, layout)?;
                let fn_ref = varargs::import_with_sig(context, stub_id, sig);
                context.builder.ins().call(fn_ref, params.as_slice())
            } else {
                let sig_ref = context.builder.import_signature(sig);
                context
                    .builder
                    .ins()
                    .call_indirect(sig_ref, val.as_value(), params.as_slice())
            };

            get_method_return(context, method_sig, inst)
        }

        LMIRInstructionKind::VaStart { .. }
        | LMIRInstructionKind::VaEnd { .. }
        | LMIRInstructionKind::VaArg { .. } => {
            return Err(raw(
                &UNSUPPORTED_FEATURE,
                ("variadic builtins".into(), "Cranelift lowering".into()),
            ))
        }

        LMIRInstructionKind::IndirectJump { .. } => {
            return Err(raw(
                &UNSUPPORTED_FEATURE,
                ("indirect goto".into(), "Cranelift lowering".into()),
            ))
        }

        LMIRInstructionKind::Return { value } => {
            match value {
                Some(value) => {
                    let return_value = context.get_value(value)?;
                    match return_value {
                        CodegenValue::Value(value)
                            if context.signature.return_type.is_memory_resident()
                                && matches!(
                                    context.signature.return_abi,
                                    LMIRReturnABI::Direct { .. }
                                ) =>
                        {
                            let values = load_return_slots(context, value)?;
                            context.builder.ins().return_(values.as_slice())
                        }
                        CodegenValue::Value(value) => context.builder.ins().return_(&[value]),
                        CodegenValue::Aggregate(values) => {
                            context.builder.ins().return_(values.as_slice())
                        }
                        CodegenValue::AggregateSlots(values) => {
                            let values = values
                                .into_iter()
                                .map(|(_, value)| value)
                                .collect::<Vec<_>>();
                            context.builder.ins().return_(values.as_slice())
                        }
                        CodegenValue::Null => context.builder.ins().return_(&[]),
                    };
                }
                None => {
                    context.builder.ins().return_(&[]);
                }
            };

            CodegenValue::Null
        }

        LMIRInstructionKind::Load {
            memory,
            ty,
            volatile,
        } => {
            let target = context.get_value(memory)?.as_value();
            let flags = if *volatile {
                MemFlagsData::new().with_volatile(true)
            } else {
                MemFlagsData::new()
            };

            CodegenValue::Value(context.builder.ins().load(
                get_cranelift_type(ty)?,
                flags,
                target,
                0,
            ))
        }

        LMIRInstructionKind::GetFunctionAddr { func } => {
            let Some(id) = context.function_ids.get(func.as_str()).cloned() else {
                panic!("INTERNAL ERROR: Function not found in codegen for GetFunctionAddr: {func}");
            };

            let func_ref = context
                .object_module
                .declare_func_in_func(id, context.builder.func);

            let pointer = context.pointer_type;
            CodegenValue::Value(context.builder.ins().func_addr(pointer, func_ref))
        }

        LMIRInstructionKind::Pointer(op) => match op {
            PtrIntrinsic::Strided {
                op,
                lhs,
                rhs,
                stride,
            } => {
                let left = context.get_value(lhs)?.as_value();
                let right = context.get_value(rhs)?.as_value();
                let stride = *stride as i64;
                let inst = match op {
                    StridedPtrOp::PTR_ADD => {
                        let scaled = context.builder.ins().imul_imm_s(right, stride);
                        context.builder.ins().iadd(left, scaled)
                    }
                    StridedPtrOp::PTR_SUB => {
                        let scaled = context.builder.ins().imul_imm_s(right, stride);
                        context.builder.ins().isub(left, scaled)
                    }
                    StridedPtrOp::PTR_DIFF => {
                        let byte_difference = context.builder.ins().isub(left, right);
                        if stride > 1 {
                            context.builder.ins().sdiv_imm_s(byte_difference, stride)
                        } else {
                            byte_difference
                        }
                    }
                };
                CodegenValue::Value(inst)
            }
            PtrIntrinsic::Compare { op, lhs, rhs } => {
                let left = context.get_value(lhs)?.as_value();
                let right = context.get_value(rhs)?.as_value();
                let cc = match op {
                    PtrCmpOp::PTR_EQ => IntCC::Equal,
                    PtrCmpOp::PTR_NEQ => IntCC::NotEqual,
                    PtrCmpOp::PTR_LT => IntCC::UnsignedLessThan,
                    PtrCmpOp::PTR_LEQ => IntCC::UnsignedLessThanOrEqual,
                    PtrCmpOp::PTR_GT => IntCC::UnsignedGreaterThan,
                    PtrCmpOp::PTR_GEQ => IntCC::UnsignedGreaterThanOrEqual,
                };
                CodegenValue::Value(context.builder.ins().icmp(cc, left, right))
            }
            PtrIntrinsic::ToInt { ptr } => {
                let bytes = usize::from(instruction.value_type.size());
                let val = context.get_value(ptr)?;
                if bytes < context.pointer_type.bytes() as usize {
                    CodegenValue::Value(
                        context.builder.ins().ireduce(
                            ir::Type::int(bytes as u16 * 8).unwrap_or_else(|| {
                                panic!("Unsupported integer size: {}", bytes * 8)
                            }),
                            val.as_value(),
                        ),
                    )
                } else {
                    val
                }
            }
        },

        LMIRInstructionKind::Int(op) => match op {
            IntIntrinsic::Binary { op, lhs, rhs } => {
                let left = context.get_value(lhs)?.as_value();
                let right = context.get_value(rhs)?.as_value();
                let inst = match op {
                    IntBinOp::INT_ADD => context.builder.ins().iadd(left, right),
                    IntBinOp::INT_SUB => context.builder.ins().isub(left, right),
                    IntBinOp::INT_SMUL | IntBinOp::INT_UMUL => {
                        context.builder.ins().imul(left, right)
                    }
                    IntBinOp::INT_SDIV => context.builder.ins().sdiv(left, right),
                    IntBinOp::INT_SMOD => context.builder.ins().srem(left, right),
                    IntBinOp::INT_UDIV => context.builder.ins().udiv(left, right),
                    IntBinOp::INT_UMOD => context.builder.ins().urem(left, right),
                    IntBinOp::INT_LSHIFT => context.builder.ins().ishl(left, right),
                    IntBinOp::INT_ARSHIFT => context.builder.ins().sshr(left, right),
                    IntBinOp::INT_LRSHIFT => context.builder.ins().ushr(left, right),
                    IntBinOp::INT_BAND => context.builder.ins().band(left, right),
                    IntBinOp::INT_BOR => context.builder.ins().bor(left, right),
                    IntBinOp::INT_BXOR => context.builder.ins().bxor(left, right),
                    IntBinOp::INT_EQ => {
                        context
                            .builder
                            .ins()
                            .icmp(IntCC::Equal, left, right)
                    }
                    IntBinOp::INT_NEQ => {
                        context
                            .builder
                            .ins()
                            .icmp(IntCC::NotEqual, left, right)
                    }
                    IntBinOp::INT_SLT => context.builder.ins().icmp(
                        IntCC::SignedLessThan,
                        left,
                        right,
                    ),
                    IntBinOp::INT_SGT => context.builder.ins().icmp(
                        IntCC::SignedGreaterThan,
                        left,
                        right,
                    ),
                    IntBinOp::INT_SLE => context.builder.ins().icmp(
                        IntCC::SignedLessThanOrEqual,
                        left,
                        right,
                    ),
                    IntBinOp::INT_SGE => context.builder.ins().icmp(
                        IntCC::SignedGreaterThanOrEqual,
                        left,
                        right,
                    ),
                    IntBinOp::INT_ULT => context.builder.ins().icmp(
                        IntCC::UnsignedLessThan,
                        left,
                        right,
                    ),
                    IntBinOp::INT_UGT => context.builder.ins().icmp(
                        IntCC::UnsignedGreaterThan,
                        left,
                        right,
                    ),
                    IntBinOp::INT_ULE => context.builder.ins().icmp(
                        IntCC::UnsignedLessThanOrEqual,
                        left,
                        right,
                    ),
                    IntBinOp::INT_UGE => context.builder.ins().icmp(
                        IntCC::UnsignedGreaterThanOrEqual,
                        left,
                        right,
                    ),
                };
                CodegenValue::Value(inst)
            }
            IntIntrinsic::Unary { op, value } => {
                let val = context.get_value(value)?.as_value();
                let inst = match op {
                    IntUnOp::INT_NEG => context.builder.ins().ineg(val),
                    IntUnOp::INT_BNOT => context.builder.ins().bnot(val),
                    IntUnOp::INT_LNOT => {
                        context
                            .builder
                            .ins()
                            .icmp_imm_s(IntCC::Equal, val, 0)
                    }
                };
                CodegenValue::Value(inst)
            }
            IntIntrinsic::Cast { value, sign_extend } => {
                let val = context.get_value(value)?.as_value();
                let target_type = get_cranelift_type(&instruction.value_type)?;
                let val_type = context.builder.func.dfg.value_type(val);
                let result = if val_type.bits() < target_type.bits() {
                    if *sign_extend {
                        context.builder.ins().sextend(target_type, val)
                    } else {
                        context.builder.ins().uextend(target_type, val)
                    }
                } else if val_type.bits() > target_type.bits() {
                    context.builder.ins().ireduce(target_type, val)
                } else {
                    val
                };
                CodegenValue::Value(result)
            }
            IntIntrinsic::ToFloat { value, signed } => {
                let val = context.get_value(value)?.as_value();
                let target_type = get_cranelift_type(&instruction.value_type)?;
                let inst = if *signed {
                    context.builder.ins().fcvt_from_sint(target_type, val)
                } else {
                    context.builder.ins().fcvt_from_uint(target_type, val)
                };
                CodegenValue::Value(inst)
            }
            IntIntrinsic::ToPtr { value, sign_extend } => {
                let val = context.get_value(value)?.as_value();
                let val_bytes = context.builder.func.dfg.value_type(val).bytes();
                let ptr_bytes = context.pointer_type.bytes();
                let inst = if val_bytes < ptr_bytes {
                    if *sign_extend {
                        context.builder.ins().sextend(context.pointer_type, val)
                    } else {
                        context.builder.ins().uextend(context.pointer_type, val)
                    }
                } else if val_bytes > ptr_bytes {
                    context.builder.ins().ireduce(context.pointer_type, val)
                } else {
                    val
                };
                CodegenValue::Value(inst)
            }
        },

        LMIRInstructionKind::Float(op) => match op {
            FloatIntrinsic::Unary { op, value } => {
                let val = context.get_value(value)?.as_value();
                match op {
                    FloatUnOp::FLOAT_NEG => CodegenValue::Value(context.builder.ins().fneg(val)),
                }
            }
            FloatIntrinsic::Binary { op, lhs, rhs } => {
                let left = context.get_value(lhs)?.as_value();
                let right = context.get_value(rhs)?.as_value();
                let inst = match op {
                    FloatBinOp::FLOAT_ADD => context.builder.ins().fadd(left, right),
                    FloatBinOp::FLOAT_SUB => context.builder.ins().fsub(left, right),
                    FloatBinOp::FLOAT_MUL => context.builder.ins().fmul(left, right),
                    FloatBinOp::FLOAT_DIV => context.builder.ins().fdiv(left, right),
                    FloatBinOp::FLOAT_EQ => {
                        context
                            .builder
                            .ins()
                            .fcmp(FloatCC::Equal, left, right)
                    }
                    FloatBinOp::FLOAT_NEQ => {
                        context
                            .builder
                            .ins()
                            .fcmp(FloatCC::NotEqual, left, right)
                    }
                    FloatBinOp::FLOAT_LT => {
                        context
                            .builder
                            .ins()
                            .fcmp(FloatCC::LessThan, left, right)
                    }
                    FloatBinOp::FLOAT_LE => context.builder.ins().fcmp(
                        FloatCC::LessThanOrEqual,
                        left,
                        right,
                    ),
                    FloatBinOp::FLOAT_GT => context.builder.ins().fcmp(
                        FloatCC::GreaterThan,
                        left,
                        right,
                    ),
                    FloatBinOp::FLOAT_GEQ => context.builder.ins().fcmp(
                        FloatCC::GreaterThanOrEqual,
                        left,
                        right,
                    ),
                };
                CodegenValue::Value(inst)
            }
            FloatIntrinsic::Cast { value } => {
                let val = context.get_value(value)?.as_value();
                let target_type = get_cranelift_type(&instruction.value_type)?;
                let val_type = context.builder.func.dfg.value_type(val);
                let inst = if val_type.bits() < target_type.bits() {
                    context.builder.ins().fpromote(target_type, val)
                } else if val_type.bits() > target_type.bits() {
                    context.builder.ins().fdemote(target_type, val)
                } else {
                    val
                };
                CodegenValue::Value(inst)
            }
            FloatIntrinsic::ToInt { value, signed } => {
                let val = context.get_value(value)?.as_value();
                let target_type = get_cranelift_type(&instruction.value_type)?;
                let inst = if *signed {
                    context.builder.ins().fcvt_to_sint(target_type, val)
                } else {
                    context.builder.ins().fcvt_to_uint(target_type, val)
                };
                CodegenValue::Value(inst)
            }
        },

        LMIRInstructionKind::BitCast { value } => {
            let value = context.get_value(value)?.as_value();
            let value_type = context.builder.func.dfg.value_type(value);
            let target_type = get_cranelift_type(&instruction.value_type)?;
            if value_type != target_type {
                unreachable!(
                    "bitcast between distinct Cranelift types ({value_type} -> {target_type}); \
                     integer <-> float bitcasts are never produced by the typechecker"
                );
            }
            CodegenValue::Value(value)
        }

        LMIRInstructionKind::Branch {
            condition,
            true_target,
            false_target,
        } => {
            let condition = context.get_value(condition)?.as_value();
            let true_block = context.get_block(&true_target.block);
            let false_block = context.get_block(&false_target.block);
            let true_args = block_arguments(context, true_target)?;
            let false_args = block_arguments(context, false_target)?;

            context
                .builder
                .ins()
                .brif(condition, true_block, &true_args, false_block, &false_args);

            CodegenValue::Null
        }

        LMIRInstructionKind::Jump { target } => {
            let block = context.get_block(&target.block);
            let args = block_arguments(context, target)?;

            context.builder.ins().jump(block, &args);

            CodegenValue::Null
        }

        LMIRInstructionKind::StructAccess {
            struct_,
            field_offset,
            ..
        } => {
            let ptr = context.get_value(struct_)?.clone();
            let _ty = &instruction.value_type;

            CodegenValue::Value(
                context
                    .builder
                    .ins()
                    .iadd_imm_s(ptr.as_value(), *field_offset as i64),
            )
        }

        LMIRInstructionKind::Store {
            memory,
            value,
            ty: _,
            volatile,
        } => {
            let target = context.get_value(memory)?.as_value();
            let value = context.get_value(value)?;
            let flags = if *volatile {
                MemFlagsData::new().with_volatile(true)
            } else {
                MemFlagsData::new()
            };

            match value {
                CodegenValue::AggregateSlots(values) => {
                    for (slot, value) in values {
                        context.builder.ins().store(
                            flags,
                            value,
                            target,
                            slot.offset as i32,
                        );
                    }
                }
                CodegenValue::Null => {
                    return Err(raw(
                        &ENTITY_REQUIREMENT,
                        ("LMIR value".into(), "a runtime representation".into(), None),
                    ));
                }
                value => {
                    context
                        .builder
                        .ins()
                        .store(flags, value.as_value(), target, 0);
                }
            }

            CodegenValue::Null
        }

        LMIRInstructionKind::Memcpy {
            dest,
            src,
            size,
            volatile,
            ..
        } => {
            let dest = context.get_value(dest)?.as_value();
            let src = context.get_value(src)?.as_value();
            let size = context.get_value(size)?.as_value();
            let target_config = context.object_module.target_config();

            if *volatile {
                emit_volatile_memcpy(context, dest, src, size);
            } else {
                context.builder.call_memcpy(target_config, dest, src, size);
            }

            CodegenValue::Null
        }

        LMIRInstructionKind::ZeroMemory {
            memory,
            ty,
            volatile,
        } => {
            let target = context.get_value(memory)?.as_value();
            let target_config = context.object_module.target_config();
            let size_literal = context
                .builder
                .ins()
                .iconst(target_config.pointer_type(), usize::from(ty.size()) as i64);

            let zero = context.builder.ins().iconst(ir::Type::int(8).unwrap(), 0);

            if *volatile {
                emit_volatile_memset(context, target, zero, size_literal);
            } else {
                context
                    .builder
                    .call_memset(target_config, target, zero, size_literal);
            }

            CodegenValue::Null
        }

        LMIRInstructionKind::JumpTable {
            value,
            targets,
            default,
        } => {
            let mut switch = Switch::new();
            let mut edges = Vec::with_capacity(targets.len());

            // Cranelift's Switch helper cannot attach block arguments. Route only
            // parameterized cases through small edge blocks that perform the jump.
            for (case, target) in targets {
                let destination = if target.args.is_empty() {
                    context.get_block(&target.block)
                } else {
                    let edge = context.builder.create_block();
                    edges.push((edge, target));
                    edge
                };
                switch.set_entry(*case as u128, destination);
            }
            let (default_block, finish_default) = if default.args.is_empty() {
                (context.get_block(&default.block), false)
            } else {
                (context.builder.create_block(), true)
            };
            let discriminant = context.get_value(value)?.as_value();
            switch.emit(&mut context.builder, discriminant, default_block);

            for (edge, target) in edges {
                context.builder.switch_to_block(edge);
                let block = context.get_block(&target.block);
                let args = block_arguments(context, target)?;
                context.builder.ins().jump(block, &args);
            }

            if finish_default {
                context.builder.switch_to_block(default_block);
                let target = context.get_block(&default.block);
                let args = block_arguments(context, default)?;
                context.builder.ins().jump(target, &args);
            }

            CodegenValue::Null
        }

        LMIRInstructionKind::CompilerAssumption { .. } => CodegenValue::Null,
        LMIRInstructionKind::Assert { condition, message } => {
            let condition = context.get_value(condition)?.as_value();
            let message = context.get_value(message)?.as_value();
            let (fail, fresh) = match context.assert_fail {
                Some(fail) => (fail, false),
                None => {
                    let fail = context.builder.create_block();
                    context
                        .builder
                        .append_block_param(fail, context.pointer_type);
                    context.builder.set_cold_block(fail);
                    context.assert_fail = Some(fail);
                    (fail, true)
                }
            };

            let next = context.builder.create_block();
            context
                .builder
                .ins()
                .brif(condition, next, &[], fail, &[ir::BlockArg::Value(message)]);
            if fresh {
                assert_fail_block(context, fail)?;
            }
            context.builder.switch_to_block(next);

            CodegenValue::Null
        }
        LMIRInstructionKind::Trap | LMIRInstructionKind::Unreachable => {
            context.builder.ins().trap(ir::TrapCode::unwrap_user(1));
            CodegenValue::Null
        }
    })
}

fn emit_volatile_memcpy(
    context: &mut FunctionState,
    dest: ir::Value,
    src: ir::Value,
    size: ir::Value,
) {
    let ptr_ty = context.pointer_type;
    let flags = MemFlagsData::new().with_volatile(true);
    let zero = context.builder.ins().iconst(ptr_ty, 0);
    let head = context.builder.create_block();
    let body = context.builder.create_block();
    let done = context.builder.create_block();
    context.builder.append_block_param(head, ptr_ty);

    context
        .builder
        .ins()
        .jump(head, &[ir::BlockArg::Value(zero)]);
    context.builder.switch_to_block(head);
    let idx = context.builder.block_params(head)[0];
    let cond = context
        .builder
        .ins()
        .icmp(IntCC::UnsignedLessThan, idx, size);
    context.builder.ins().brif(cond, body, &[], done, &[]);

    context.builder.switch_to_block(body);
    let src_ptr = context.builder.ins().iadd(src, idx);
    let dest_ptr = context.builder.ins().iadd(dest, idx);
    let byte = context.builder.ins().load(ir::types::I8, flags, src_ptr, 0);
    context.builder.ins().store(flags, byte, dest_ptr, 0);
    let next = context.builder.ins().iadd_imm_u(idx, 1);
    context
        .builder
        .ins()
        .jump(head, &[ir::BlockArg::Value(next)]);

    context.builder.switch_to_block(done);
}

fn emit_volatile_memset(
    context: &mut FunctionState,
    dest: ir::Value,
    val: ir::Value,
    size: ir::Value,
) {
    let ptr_ty = context.pointer_type;
    let flags = MemFlagsData::new().with_volatile(true);
    let zero = context.builder.ins().iconst(ptr_ty, 0);
    let head = context.builder.create_block();
    let body = context.builder.create_block();
    let done = context.builder.create_block();
    context.builder.append_block_param(head, ptr_ty);

    context
        .builder
        .ins()
        .jump(head, &[ir::BlockArg::Value(zero)]);
    context.builder.switch_to_block(head);
    let idx = context.builder.block_params(head)[0];
    let cond = context
        .builder
        .ins()
        .icmp(IntCC::UnsignedLessThan, idx, size);
    context.builder.ins().brif(cond, body, &[], done, &[]);

    context.builder.switch_to_block(body);
    let dest_ptr = context.builder.ins().iadd(dest, idx);
    context.builder.ins().store(flags, val, dest_ptr, 0);
    let next = context.builder.ins().iadd_imm_u(idx, 1);
    context
        .builder
        .ins()
        .jump(head, &[ir::BlockArg::Value(next)]);

    context.builder.switch_to_block(done);
}
