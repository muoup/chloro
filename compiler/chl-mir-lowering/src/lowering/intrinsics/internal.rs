use crate::lowering::memory;
use chl_lmir::{LMIRInstructionKind, LMIRValue};
use chl_mir::{MIRInternalIntrinsic, MIRVAIntrinsic};
use chl_tokens::TokenRange;

use crate::context::FunctionContext;
use crate::lowering::values::{read, write_target};

use super::output;

pub(super) fn lower(
    context: &mut FunctionContext<'_, '_>,
    op: &MIRInternalIntrinsic,
    span: &TokenRange,
) {
    use MIRInternalIntrinsic as I;
    match op {
        I::AdoptPlace { place, address } => {
            let result = context.places[place].clone();
            let address = read(context, address);
            let LMIRValue::Register { register, ty } = result else {
                unreachable!("adopted place must have a reserved pointer register")
            };
            context.emit(
                LMIRInstructionKind::Alias { value: address },
                ty,
                Some(register),
            );
        }
        I::PlaceAddress { out, place } => {
            write_target(context, out, context.places[place].clone(), None);
        }
        I::Bitcast { out, value, .. } => {
            let value = read(context, value);
            output(context, out, LMIRInstructionKind::BitCast { value });
        }
        I::Assume { condition } => {
            let condition = read(context, condition);
            memory::void(
                context,
                LMIRInstructionKind::CompilerAssumption { condition },
            );
        }
        I::Assert { condition, message } => {
            let condition = read(context, condition);
            let located_message = span.source_bounds().and_then(|(file, start, _)| {
                let line = context.global.source_line(file, start)?;
                Some(format!("{message} ({}:{line})", file.display()))
            });
            let message = LMIRValue::Global(
                context
                    .global
                    .string(located_message.as_deref().unwrap_or(message)),
            );
            memory::void(context, LMIRInstructionKind::Assert { condition, message });
        }
        I::Trap => {
            memory::void(context, LMIRInstructionKind::Trap);
        }
    }
}

pub(super) fn variadic(context: &mut FunctionContext<'_, '_>, op: &MIRVAIntrinsic) {
    match op {
        MIRVAIntrinsic::VaStart { list, last } => {
            let list = read(context, list);
            let last = read(context, last);
            memory::void(context, LMIRInstructionKind::VaStart { list, last });
        }
        MIRVAIntrinsic::VaEnd { list } => {
            let list = read(context, list);
            memory::void(context, LMIRInstructionKind::VaEnd { list });
        }
        MIRVAIntrinsic::VaArg { out, list, ty } => {
            let list = read(context, list);
            output(
                context,
                out,
                LMIRInstructionKind::VaArg {
                    list,
                    ty: context.ty(*ty),
                },
            );
        }
    }
}
