use chl_hmir::{
    HMIRDefID, HMIRDefKind, HMIRFunction,
    expr::{HMIRExprID, HMIRExprKind},
    ty::{
        HMIRExprTypeKind, HMIRNominal, HMIRTypeID, HMIRTypeKind, HMIRUndefined,
        aggregate::HMIRFieldDef, context::HMIRTypeContext,
    },
};
use chl_log::{
    CHLResult,
    catalogue::{mir, typecheck},
};
use chl_tokens::TokenRange;

use crate::{
    emit::storage,
    env::{
        function::{ComptimeContext, FnContext, LocalLoweringContext, memory::layout},
        resolver::{CompletingSource, demand},
    },
    eval::{
        call,
        deduce::pattern::{self, AliasScope, Form, Substituted},
        eval, eval_type,
        flow::{self, EvalExit},
        name, staged, symbol,
    },
    log::hmir_error,
    lower::{
        declaration,
        types::{mir_float, mir_int},
    },
    value::{self, HMIRValue},
};

pub(super) fn resolve_alignment(
    context: &mut LocalLoweringContext,
    ty: HMIRTypeID,
    span: &TokenRange,
) -> CHLResult<Option<usize>> {
    if demand::complete(context.env_mut(), ty)? {
        return Ok(Some(layout(context.env_mut(), ty, span)?.alignment()));
    }

    if let HMIRTypeKind::Array { element, .. } = *context.env().resolve_kind(ty) {
        return resolve_alignment(context, element, span);
    }

    let base = context.env().underlying(ty);
    let Some(entry) = context.env().resolver().layout.completing.get(&base) else {
        return Ok(None);
    };
    if let Some(alignment) = entry.recorded_alignment {
        return Ok(Some(alignment));
    }
    if entry.resolving {
        return Ok(None);
    }

    let source = entry.source.clone();
    context
        .env_mut()
        .resolver_mut()
        .layout
        .completing
        .get_mut(&base)
        .expect("completing aggregate exists")
        .resolving = true;
    let result = resolve_source(context, &source, span);
    if let Some(entry) = context.env_mut().resolver_mut().layout.completing.get_mut(&base) {
        entry.resolving = false;
        if let Ok(Some(alignment)) = result {
            entry.recorded_alignment = Some(alignment);
        }
    }
    result
}

fn resolve_source(
    context: &mut LocalLoweringContext,
    source: &CompletingSource,
    span: &TokenRange,
) -> CHLResult<Option<usize>> {
    match source {
        CompletingSource::Global(def) => {
            let unit = context.unit(def.brand());
            let source_def = unit
                .resolve_def(*def)
                .expect("completing global exists in its unit");
            let HMIRDefKind::ComptimeGlobal(global) = declaration::canonical(source_def).kind()
            else {
                return Ok(None);
            };
            let form = Form {
                source: Some(def.brand()),
                ..Form::new(global.body(), global.initializer())
            };
            resolve_form(context, form, span)
        }
        CompletingSource::Template { def, args } => {
            let function = symbol::function(context.env_mut(), *def)?;
            let Some(definition) = function.def() else {
                return Ok(None);
            };
            let scope = AliasScope {
                def: *def,
                function: &function,
                arguments: vec![None; function.params().len()],
                values: args.iter().cloned().map(Some).collect(),
                parent: None,
            };
            let form = Form {
                body: function.body(),
                expr: definition.root(),
                scope: Some(&scope),
                source: Some(def.brand()),
                argument: false,
                eta: false,
            };
            resolve_form(context, form, span)
        }
    }
}

fn resolve_form(
    context: &mut LocalLoweringContext,
    form: Form<'_>,
    span: &TokenRange,
) -> CHLResult<Option<usize>> {
    let form = match form.resolve() {
        Some(Substituted::Form(form)) => form,
        Some(Substituted::Value(value)) => {
            let Some(ty) = value::as_type(value) else {
                return Ok(None);
            };
            return resolve_alignment(context, ty, span);
        }
        None => return Ok(None),
    };

    match form.body.expr(form.expr).kind() {
        HMIRExprKind::BindType { ty, .. } => resolve_form(context, form.at(*ty), span),
        HMIRExprKind::Type(ty) => {
            let arch = context.env().architecture();
            match ty.kind() {
                HMIRExprTypeKind::Void
                | HMIRExprTypeKind::Unreachable
                | HMIRExprTypeKind::Str(_)
                | HMIRExprTypeKind::Type(_)
                | HMIRExprTypeKind::Staged(..)
                | HMIRExprTypeKind::Dependent
                | HMIRExprTypeKind::Function { .. } => Ok(Some(1)),
                HMIRExprTypeKind::Int(int_ty) => {
                    Ok(Some(mir_int(int_ty.width()).bytes().min(arch.pointer_size())))
                }
                HMIRExprTypeKind::Float(float_ty) => Ok(Some(
                    mir_float(float_ty.width()).bytes().min(arch.pointer_size()),
                )),
                HMIRExprTypeKind::PointerTo { .. } | HMIRExprTypeKind::ReferenceTo { .. } => {
                    Ok(Some(arch.pointer_alignment()))
                }
                HMIRExprTypeKind::Builtin { alignment, .. } => Ok(Some((*alignment).max(1))),
                HMIRExprTypeKind::Nominal(HMIRNominal::Aligned { .. }) => Ok(None),
                HMIRExprTypeKind::Nominal(nominal) => {
                    resolve_form(context, form.at(*nominal.inner()), span)
                }
                HMIRExprTypeKind::Array { element, .. } => {
                    resolve_form(context, form.at(*element), span)
                }
                HMIRExprTypeKind::Struct { fields, packed } => {
                    resolve_aggregate(context, form, fields, true, *packed, span)
                }
                HMIRExprTypeKind::Union { fields, packed } => {
                    resolve_aggregate(context, form, fields, false, *packed, span)
                }
                HMIRExprTypeKind::TaggedUnion { fields } => {
                    resolve_aggregate(context, form, fields, false, false, span)
                }
                HMIRExprTypeKind::Undefined(_) => Ok(None),
            }
        }
        HMIRExprKind::Call {
            callee,
            args,
            named,
        } => {
            if let Some((def, curried)) = resolve_callee(context, form, *callee, span)? {
                let function = symbol::function(context.env_mut(), def)?;
                if let Some(root) = layout_body(&function) {
                    if form.scope.is_some_and(|scope| scope.contains(def)) {
                        return Ok(None);
                    }
                    let Ok((bound, false)) = call::bind(
                        Some(&function),
                        function.signature(),
                        &curried,
                        form.body,
                        args,
                        named,
                        &symbol::name(context.env(), def),
                        form.body.expr(form.expr).span(),
                    ) else {
                        return Ok(None);
                    };
                    let scope = pattern::bind_alias(form, def, &function, &curried, bound);
                    let expanded = Form {
                        body: function.body(),
                        expr: root,
                        scope: Some(&scope),
                        source: Some(def.brand()),
                        argument: false,
                        eta: false,
                    };
                    return resolve_form(context, expanded, span);
                }
            }
            let Some(ty) = eval_form_type(context, form, span)? else {
                return Ok(None);
            };
            resolve_alignment(context, ty, span)
        }
        HMIRExprKind::Local(_) => Ok(None),
        _ => {
            let Some(ty) = eval_form_type(context, form, span)? else {
                return Ok(None);
            };
            resolve_alignment(context, ty, span)
        }
    }
}

fn resolve_aggregate(
    context: &mut LocalLoweringContext,
    form: Form<'_>,
    fields: &[HMIRFieldDef<HMIRExprID>],
    is_struct: bool,
    packed: bool,
    span: &TokenRange,
) -> CHLResult<Option<usize>> {
    if packed {
        return Ok(None);
    }
    let mut alignment = 1usize;
    for field in fields {
        if !field.has_payload() {
            continue;
        }
        if let Some(width) = field.bit_width()
            && (width == 0 || field.name().is_none())
        {
            continue;
        }
        let field_form = form.at(*field.ty());
        let field_alignment = if is_struct
            && let Some(Substituted::Form(resolved)) = field_form.resolve()
            && let HMIRExprKind::Type(ty) = resolved.body.expr(resolved.expr).kind()
            && let HMIRExprTypeKind::Undefined(HMIRUndefined::Array { element }) = ty.kind()
        {
            resolve_form(context, resolved.at(*element), span)?
        } else {
            resolve_form(context, field_form, span)?
        };
        let Some(field_alignment) = field_alignment else {
            return Ok(None);
        };
        alignment = alignment.max(field_alignment);
    }
    Ok(Some(alignment))
}

fn resolve_callee(
    context: &mut LocalLoweringContext,
    form: Form<'_>,
    callee: HMIRExprID,
    span: &TokenRange,
) -> CHLResult<Option<(HMIRDefID, Vec<Option<HMIRValue>>)>> {
    let callee_form = match form.at(callee).resolve() {
        Some(Substituted::Form(form)) => form,
        Some(Substituted::Value(value)) => {
            return Ok(extract_function(value.clone()));
        }
        None => return Ok(None),
    };
    let expr = callee_form.body.expr(callee_form.expr);
    let source = callee_form.source.unwrap_or_else(|| context.source());
    match expr.kind() {
        HMIRExprKind::Def(def) => Ok(Some((*def, Vec::new()))),
        HMIRExprKind::Name { name: ident, tag } => {
            let def = context.relocated(source, |context| {
                name::resolve(context, expr.span(), ident, *tag)
            })?;
            Ok(def.map(|def| (def, Vec::new())))
        }
        _ => {
            let Some(value) = eval_form_value(context, callee_form, span)? else {
                return Ok(None);
            };
            Ok(extract_function(value))
        }
    }
}

fn layout_body(function: &HMIRFunction) -> Option<HMIRExprID> {
    if let Some(root) = function.transparent_body() {
        return Some(root);
    }
    if !function.returns_type() {
        return None;
    }
    let root = function.def()?.root();
    matches!(function.body().expr(root).kind(), HMIRExprKind::Type(_)).then_some(root)
}

fn extract_function(value: HMIRValue) -> Option<(HMIRDefID, Vec<Option<HMIRValue>>)> {
    let (callee, curried) = match value::into_application(value) {
        Ok(application) => (*application.callee, application.args),
        Err(callee) => (callee, Vec::new()),
    };
    Some((value::as_function(&callee)?, curried))
}

fn eval_form_type(
    context: &mut LocalLoweringContext,
    form: Form<'_>,
    span: &TokenRange,
) -> CHLResult<Option<HMIRTypeID>> {
    in_form_context(context, form, span, |child| {
        eval_type(child, form.body, form.expr)
            .and_then(|evaluation| Ok(flow::top(evaluation.description())?))
    })
}

fn eval_form_value(
    context: &mut LocalLoweringContext,
    form: Form<'_>,
    span: &TokenRange,
) -> CHLResult<Option<HMIRValue>> {
    in_form_context(context, form, span, |child| {
        eval(child, form.body, form.expr)?.ready()
    })
}

fn in_form_context<T>(
    context: &mut LocalLoweringContext,
    form: Form<'_>,
    span: &TokenRange,
    run: impl FnOnce(&mut LocalLoweringContext) -> crate::eval::EvalResult<T>,
) -> CHLResult<Option<T>> {
    let Some(bindings) = collect_bindings(form) else {
        return Ok(None);
    };
    let source = form.source.unwrap_or_else(|| context.source());
    let mut child = context
        .child(None, FnContext::Comptime(ComptimeContext::new()), None)
        .sourced(source);
    for (local, value) in bindings {
        let decl = form.body.local(local);
        let target = storage::allocate(&mut child, value.ty(), decl.name().cloned(), decl.span())?;
        crate::eval::storage::initialize(&mut child, &target, Some(&value), decl.span())?;
        storage::bind_local(&mut child, local, target);
    }
    match run(&mut child) {
        Ok(value) => Ok(Some(value)),
        Err(EvalExit::Diagnostic(error)) if error.code() == typecheck::INCOMPLETE_TYPE.code => {
            Ok(None)
        }
        Err(EvalExit::Diagnostic(error)) => Err(error),
        Err(EvalExit::Stop(_)) => Err(hmir_error(span, &mir::COMPTIME_CONTROL_ESCAPE, ())),
    }
}

fn collect_bindings(form: Form<'_>) -> Option<Vec<(chl_hmir::body::HMIRLocalID, HMIRValue)>> {
    let references = staged::references(form.body, form.expr);
    if references.is_empty() {
        return Some(Vec::new());
    }
    let scope = form.scope?;
    let mut bindings = Vec::with_capacity(references.len());
    for local in references {
        let index = scope.function.params().iter().position(|param| *param == local)?;
        let value = if let Some(arg) = scope.arguments[index] {
            match arg.resolve()? {
                Substituted::Value(value) => value.clone(),
                Substituted::Form(_) => return None,
            }
        } else {
            scope.values.get(index).and_then(Option::as_ref)?.clone()
        };
        bindings.push((local, value));
    }
    Some(bindings)
}
