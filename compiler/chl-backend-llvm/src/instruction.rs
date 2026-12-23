mod calls;
mod control_flow;
mod memory;
mod operations;
mod variadic;

use std::cell::Cell;

use crate::log::LLVMResult;
use crate::{CodegenValue, FunctionState, GlobalState};
use chl_lmir::{LMIRInstruction, LMIRInstructionKind};

thread_local! {
    // Modules are compiled single-threaded, but multiple modules can be compiled
    // in parallel, so this counter is thread-local and cannot collide across modules.
    static NUM: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn reset_num() {
    NUM.with(|num| num.set(0));
}

pub(crate) fn inst_num() -> String {
    NUM.with(|num| {
        let current = num.get();
        num.set(current + 1);
        format!("inst_{current}")
    })
}

pub(crate) fn generate_instruction<'a, 'b>(
    global_state: &GlobalState<'a>,
    function_state: &FunctionState<'a, 'b>,
    instruction: &LMIRInstruction,
) -> LLVMResult<CodegenValue<'a>> {
    match &instruction.kind {
        LMIRInstructionKind::Alias { value } => function_state.get_value(value),
        LMIRInstructionKind::GetFunctionAddr { func } => {
            calls::generate_get_function_addr(global_state, func)
        }
        LMIRInstructionKind::Allocate { ty, alignment } => {
            memory::generate_allocate(function_state, ty, *alignment)
        }
        LMIRInstructionKind::StructAccess {
            struct_,
            field_index,
            struct_type,
            ..
        } => memory::generate_struct_access(function_state, struct_, struct_type, *field_index),
        LMIRInstructionKind::Store {
            value,
            ty,
            memory,
            volatile,
        } => memory::generate_store(global_state, function_state, memory, value, ty, *volatile),
        LMIRInstructionKind::Memcpy {
            dest,
            src,
            size,
            alignment,
            volatile,
        } => memory::generate_memcpy(
            global_state,
            function_state,
            dest,
            src,
            size,
            *alignment,
            *volatile,
        ),
        LMIRInstructionKind::Load {
            memory,
            ty,
            volatile,
        } => memory::generate_load(global_state, function_state, memory, ty, *volatile),
        LMIRInstructionKind::ZeroMemory {
            memory,
            ty,
            volatile,
        } => memory::generate_zero_memory(global_state, function_state, memory, ty, *volatile),
        LMIRInstructionKind::DirectCall {
            func,
            args,
            method_sig,
        } => calls::generate_direct_call(global_state, function_state, func, args, method_sig),
        LMIRInstructionKind::IndirectCall {
            func_ptr,
            args,
            method_sig,
        } => {
            calls::generate_indirect_call(global_state, function_state, func_ptr, args, method_sig)
        }
        LMIRInstructionKind::VaStart { list, .. } => {
            variadic::generate_va_start(global_state, function_state, list)
        }
        LMIRInstructionKind::VaEnd { list } => {
            variadic::generate_va_end(global_state, function_state, list)
        }
        LMIRInstructionKind::VaArg { list, ty } => {
            variadic::generate_va_arg(global_state, function_state, list, ty)
        }
        LMIRInstructionKind::BitCast { value } => operations::generate_bit_cast(
            global_state,
            function_state,
            value,
            &instruction.value_type,
        ),
        LMIRInstructionKind::Int(op) => operations::generate_int_intrinsic(
            global_state,
            function_state,
            op,
            &instruction.value_type,
        ),
        LMIRInstructionKind::Float(op) => operations::generate_float_intrinsic(
            global_state,
            function_state,
            op,
            &instruction.value_type,
        ),
        LMIRInstructionKind::Pointer(op) => operations::generate_ptr_intrinsic(
            global_state,
            function_state,
            op,
            &instruction.value_type,
        ),
        LMIRInstructionKind::Branch {
            condition,
            true_target,
            false_target,
        } => control_flow::generate_branch(
            global_state,
            function_state,
            condition,
            true_target,
            false_target,
        ),
        LMIRInstructionKind::Jump { target } => control_flow::generate_jump(function_state, target),
        LMIRInstructionKind::IndirectJump { address, targets } => {
            control_flow::generate_indirect_jump(function_state, address, targets)
        }
        LMIRInstructionKind::JumpTable {
            value,
            targets,
            default,
        } => {
            control_flow::generate_jump_table(global_state, function_state, value, targets, default)
        }
        LMIRInstructionKind::Return { value } => {
            control_flow::generate_return(global_state, function_state, value.as_ref())
        }
        LMIRInstructionKind::CompilerAssumption { .. } => {
            // TODO: Implement assumptions in LLVM.
            Ok(CodegenValue::Null)
        }
        LMIRInstructionKind::Assert { condition, message } => {
            control_flow::generate_assert(global_state, function_state, condition, message)
        }
        LMIRInstructionKind::Trap => control_flow::generate_trap(global_state, function_state),
        LMIRInstructionKind::Unreachable => control_flow::generate_unreachable(function_state),
    }
}
