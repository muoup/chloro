use crate::{
    MIRInstruction,
    expr::{instruction::MIRInstructionKind, intrinsic::*},
    value::{MIRBindable, MIRBlockTarget, MIRTarget, MIRValue},
};

pub fn successors(kind: &MIRInstruction) -> Vec<&MIRBlockTarget> {
    match &kind.kind {
        MIRInstructionKind::Jump { target } => vec![target],
        MIRInstructionKind::Branch {
            true_target,
            false_target,
            ..
        } => vec![true_target, false_target],
        MIRInstructionKind::CaseBranch { cases, default, .. } => {
            let default_iter = default.iter();
            let cases_iter = cases.iter().map(|(_, target)| target);

            cases_iter.chain(default_iter).collect()
        }
        MIRInstructionKind::IndirectJump { targets, .. } => targets.iter().collect(),
        _ => vec![],
    }
}

pub fn visit_bindable_uses(kind: &MIRInstructionKind, mut visit: impl FnMut(MIRBindable)) {
    fn visit_value(value: &MIRValue, visit: &mut impl FnMut(MIRBindable)) {
        match value {
            MIRValue::Register(register) => visit(MIRBindable::Register(*register)),
            MIRValue::PlaceRef { place, .. } => visit(MIRBindable::Place(*place)),
            MIRValue::Indirect { value, .. } => visit_value(value.as_ref(), visit),
            MIRValue::GlobalRef(_) | MIRValue::Immediate(_) => {}
        }
    }

    fn visit_target(target: &MIRTarget, visit: &mut impl FnMut(MIRBindable)) {
        if let MIRTarget::Indirect { value, .. } = target {
            visit_value(value, visit)
        }
    }

    fn intrinsic(op: &MIRIntrinsic, visit: &mut impl FnMut(MIRBindable)) {
        if let Some(output) = op.output_target() {
            visit_target(output, visit);
        }
        match op {
            MIRIntrinsic::Int { op, .. } => op.visit_values(|value| visit_value(value, visit)),
            MIRIntrinsic::Float { op, .. } => op.visit_values(|value| visit_value(value, visit)),
            MIRIntrinsic::Pointer { op, .. } => op.visit_values(|value| visit_value(value, visit)),
            MIRIntrinsic::Aggregate(op) => match op {
                MIRAggregateIntrinsic::SumIndex { value: input, .. } => visit_value(input, visit),
                MIRAggregateIntrinsic::SumVariant { base, .. }
                | MIRAggregateIntrinsic::StructField { base, .. } => visit_value(base, visit),
                MIRAggregateIntrinsic::AggregateInit { fields, .. } => {
                    for (_, field) in fields {
                        visit_value(field, visit);
                    }
                }
            },
            MIRIntrinsic::Internal(op) => match op {
                MIRInternalIntrinsic::AdoptPlace { address: value, .. }
                | MIRInternalIntrinsic::Bitcast { value, .. }
                | MIRInternalIntrinsic::Assert {
                    condition: value, ..
                }
                | MIRInternalIntrinsic::Assume { condition: value } => visit_value(value, visit),
                MIRInternalIntrinsic::PlaceAddress { place, .. } => {
                    visit(MIRBindable::Place(*place))
                }
                MIRInternalIntrinsic::Trap => {}
            },
            MIRIntrinsic::VA(op) => match op {
                MIRVAIntrinsic::VaStart { list, last } => {
                    visit_value(list, visit);
                    visit_value(last, visit);
                }
                MIRVAIntrinsic::VaEnd { list } | MIRVAIntrinsic::VaArg { list, .. } => {
                    visit_value(list, visit)
                }
            },
        }
    }

    match kind {
        MIRInstructionKind::Initialize { .. } | MIRInstructionKind::Unreachable => {}
        MIRInstructionKind::RequireLive { place } => visit(MIRBindable::Place(*place)),
        MIRInstructionKind::Lift { source, .. } => visit_target(source, &mut visit),
        MIRInstructionKind::BindLifetime {
            bind: MIRBindable::Register(register),
            ..
        } => visit(MIRBindable::Register(*register)),
        MIRInstructionKind::Invalidate { .. } | MIRInstructionKind::BindLifetime { .. } => {}
        MIRInstructionKind::Store {
            target: destination,
            value: input,
            ..
        } => {
            if let MIRTarget::Place(place) = destination {
                visit(MIRBindable::Place(*place));
            }
            visit_target(destination, &mut visit);
            visit_value(input, &mut visit);
        }
        MIRInstructionKind::Call { callee, args, .. } => {
            visit_value(callee, &mut visit);
            for arg in args {
                visit_value(arg, &mut visit);
            }
        }
        MIRInstructionKind::IntrinsicOp(op) => intrinsic(op, &mut visit),
        MIRInstructionKind::Return { value: returned } => {
            if let Some(returned) = returned {
                visit_value(returned, &mut visit);
            }
        }
        MIRInstructionKind::Jump { .. } => {}
        MIRInstructionKind::Branch { cond, .. } => visit_value(cond, &mut visit),
        MIRInstructionKind::CaseBranch { value, .. } => visit_value(value, &mut visit),
        MIRInstructionKind::IndirectJump { address, .. } => visit_value(address, &mut visit),
    }
}
