use super::parser::LocalName;
use super::types::TagScope;
use crate::parse::{ParserData, try_parse_simple_identifier};
use crate::{
    assert_token_matches,
    log::{parse_point_error, parse_underline_error},
    next_kind, peek_kind, peek_next_kind, try_next,
};
use chl_hir::ast::expression::{
    HIRBinOp, HIRClosureParam, HIRExprKind, HIRExpression, HIRInitIndex, HIRMemberDesignator,
    HIRUnOp, HIRUnpackBinding,
};
use chl_hir::ast::pattern::{HIRBindingMode, HIRPattern};
use chl_hir::ast::types::{DeclaredContextuality, HIRTypeKind, HIRTypeLookup};
use chl_log::CHLResult;
use chl_log::catalogue::parse::*;
use chl_namespace::module::QualifiedName;
use chl_tokens::token::{KeywordType, OperatorType, PunctuatorType, TokenKind};
use chl_tokens::{identifier, intrinsic, keyword, operator, punctuator, specifier};
use chl_util::identifier::CHLIdent;
use chl_util::unsafe_float::FloatWrapper;

use crate::parse::operators::{
    EMIT_RBP, InfixOp, PostfixOp, next_infix, parse_prefix_unop, peek_postfix, prefix_rbp,
    take_emit,
};
use crate::parse::types::{
    DeclaratorKind, TypePosition, application_suffix, parse_abstract_type, parse_args,
    parse_declaration_head, parse_declarator, parse_typed_declarator, starts_type,
};
use crate::parse::{
    parse_block, parse_expression_block, parse_intrinsic, try_parse_qualified_name,
};

fn parse_at_intrinsic_expr(
    data: &mut ParserData,
    ident: &str,
    start_index: usize,
) -> CHLResult<HIRExpression> {
    assert_token_matches!(
        data.tokens,
        TokenKind::CompilerIdentifier(_),
        "an '@' intrinsic"
    );

    match ident {
        "unsafe" => {
            let expr = if peek_kind!(data.tokens, punctuator!(OpenBrace)) {
                parse_block(data)?
            } else {
                assert_token_matches!(data.tokens, punctuator!(OpenParen), "'('");
                let expr = parse_expr(data)?;
                assert_token_matches!(data.tokens, punctuator!(CloseParen), "')'");
                expr
            };

            Ok(HIRExprKind::Unsafe {
                expr: Box::new(expr),
            }
            .into_expr(
                start_index,
                data.tokens.index,
                data.token_range(start_index, data.tokens.index),
            ))
        }

        "reify" => {
            let mut args = parse_args(data)?.into_iter();
            let (Some(signature), Some(value), None) = (args.next(), args.next(), args.next())
            else {
                return parse_point_error(
                    &data.tokens,
                    &EXPECTED_SYNTAX,
                    (
                        "a signature and a staged value".into(),
                        Some("in @reify".into()),
                    ),
                );
            };

            Ok(HIRExprKind::Reify {
                signature: Box::new(signature),
                value: Box::new(value),
            }
            .into_expr(
                start_index,
                data.tokens.index,
                data.token_range(start_index, data.tokens.index),
            ))
        }

        "unpack" => {
            assert_token_matches!(data.tokens, punctuator!(OpenParen), "'('");
            let expr = parse_expr(data)?;
            assert_token_matches!(data.tokens, punctuator!(CloseParen), "')'");
            assert_token_matches!(data.tokens, punctuator!(OpenBrace), "'{'");

            let mut bindings = Vec::new();
            while !try_next!(data.tokens, punctuator!(CloseBrace)) {
                let Some(field) = try_parse_simple_identifier(&mut data.tokens) else {
                    return parse_point_error(
                        &data.tokens,
                        &EXPECTED_SYNTAX,
                        (
                            "a field identifier".into(),
                            Some("in @unpack binding".into()),
                        ),
                    );
                };
                assert_token_matches!(data.tokens, punctuator!(Colon), "':'");
                let Some(binding) = try_parse_simple_identifier(&mut data.tokens) else {
                    return parse_point_error(
                        &data.tokens,
                        &EXPECTED_SYNTAX,
                        (
                            "a binding identifier".into(),
                            Some("in @unpack binding".into()),
                        ),
                    );
                };

                bindings.push(HIRUnpackBinding { field, binding });

                if !try_next!(data.tokens, operator!(Comma)) {
                    assert_token_matches!(data.tokens, punctuator!(CloseBrace), "'}'");
                    break;
                }
            }
            for binding in &bindings {
                data.note_local_name(binding.binding.clone(), LocalName::Value);
            }

            Ok(HIRExprKind::Unpack {
                expr: Box::new(expr),
                bindings,
            }
            .into_expr(
                start_index,
                data.tokens.index,
                data.token_range(start_index, data.tokens.index),
            ))
        }

        _ => {
            let args = parse_args(data)?;

            Ok(HIRExprKind::Intrinsic {
                path: CHLIdent::new(ident),
                args,
            }
            .into_expr(
                start_index,
                data.tokens.index,
                data.token_range(start_index, data.tokens.index),
            ))
        }
    }
}

pub(crate) fn parse_expr(data: &mut ParserData) -> CHLResult<HIRExpression> {
    parse_expr_bp(data, 0, TypePosition::Expression)
}

fn parse_expr_bp(
    data: &mut ParserData,
    min_bp: u8,
    position: TypePosition,
) -> CHLResult<HIRExpression> {
    let mut lhs = parse_prefix(data, position)?;

    loop {
        if let Some((l_bp, op)) = peek_postfix(data) {
            if l_bp < min_bp {
                break;
            }
            lhs = parse_postfix_op(data, lhs, op)?;
            continue;
        }
        let Some((r_bp, op)) = next_infix(data, min_bp) else {
            break;
        };
        lhs = parse_infix_op(data, lhs, op, r_bp)?;
    }

    Ok(lhs)
}

fn parse_prefix(data: &mut ParserData, position: TypePosition) -> CHLResult<HIRExpression> {
    let start = data.tokens.index;
    if let Some(qualifier) = take_emit(data) {
        if try_next!(data.tokens, punctuator!(Dollar)) {
            data.change_comma_mode(false);
            let expr = parse_expr(data);
            data.pop_comma_mode();
            let expr = Box::new(expr?);
            let end = data.tokens.index;
            let range = data.token_range(start, end);
            return Ok(HIRExprKind::Emit { expr, qualifier }.into_expr(start, end, range));
        }
        let rhs = parse_expr_bp(data, EMIT_RBP, position)?;
        let end = data.tokens.index;
        let range = data.token_range(start, start + 1).cover(&rhs.range);
        return Ok(HIRExprKind::Emit {
            expr: Box::new(rhs),
            qualifier,
        }
        .into_expr(start, end, range));
    }

    let as_target = matches!(position, TypePosition::AsTarget);
    let is_qualified_type = peek_kind!(data.tokens, operator!(Minus) | operator!(Plus))
        && crate::parse::types::qualified_type(data);
    if !is_qualified_type {
        if let Some(op) = parse_prefix_unop(data, !as_target)? {
            let r_bp = prefix_rbp(&op);
            let rhs = parse_expr_bp(data, r_bp, position)?;
            let range = rhs.range.clone();
            return Ok(HIRExprKind::UnOp {
                operator: op,
                operand: Box::new(rhs),
            }
            .into_expr(
                data.tokens.index.saturating_sub(1),
                data.tokens.index,
                range,
            ));
        }
    }

    parse_primary(data, position)
}

fn parse_postfix_op(
    data: &mut ParserData,
    lhs: HIRExpression,
    op: PostfixOp,
) -> CHLResult<HIRExpression> {
    match op {
        PostfixOp::ScopeAccess => {
            data.tokens.next();
            let Some(member) = try_parse_simple_identifier(&mut data.tokens) else {
                return parse_point_error(
                    &data.tokens,
                    &EXPECTED_SYNTAX,
                    ("a member name".into(), Some("after '::'".into())),
                );
            };
            let end = data.tokens.index;
            let range = lhs
                .range
                .cover(&data.token_range(end.saturating_sub(1), end));
            Ok(HIRExprKind::ScopeAccess {
                base: Box::new(lhs),
                member,
            }
            .into_expr(end.saturating_sub(1), end, range))
        }
        PostfixOp::Call => parse_call(data, lhs),
        PostfixOp::Index => {
            let start = data.tokens.index;
            data.tokens.next();
            let rhs = if try_next!(data.tokens, punctuator!(CloseBracket)) {
                HIRExprKind::Void.into_expr(
                    start,
                    data.tokens.index,
                    data.token_range(start, data.tokens.index),
                )
            } else {
                let index = parse_expr(data)?;
                assert_token_matches!(data.tokens, punctuator!(CloseBracket), "']'");
                index
            };
            let end = data.tokens.index;
            let range = lhs.range.cover(&data.token_range(start, end));
            Ok(HIRExprKind::BinOp {
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                op: HIRBinOp::ArrayIndex,
            }
            .into_expr(end.saturating_sub(1), end, range))
        }
        PostfixOp::Access { indirect } => {
            data.tokens.next();
            let start = data.tokens.index;
            let Some(member) = try_parse_simple_identifier(&mut data.tokens) else {
                return parse_point_error(&data.tokens, &EXPECTED_SYNTAX, ("a member name".into(), None));
            };
            let member = data.expr_from(
                start,
                HIRExprKind::Identifier {
                    name: QualifiedName::root(member),
                },
            );
            let range = lhs.range.cover(&member.range);
            let end = data.tokens.index;
            Ok(HIRExprKind::BinOp {
                lhs: Box::new(lhs),
                rhs: Box::new(member),
                op: HIRBinOp::Access { indirect },
            }
            .into_expr(end.saturating_sub(1), end, range))
        }
        PostfixOp::Is => {
            data.tokens.next();
            let pattern = parse_pattern(data)?;
            let range = lhs.range.clone();
            let end = data.tokens.index;
            Ok(HIRExprKind::UnOp {
                operator: HIRUnOp::Is(Box::new(pattern)),
                operand: Box::new(lhs),
            }
            .into_expr(end.saturating_sub(1), end, range))
        }
        PostfixOp::UnOp(operator) => {
            data.tokens.next();
            let range = lhs.range.clone();
            let end = data.tokens.index;
            Ok(HIRExprKind::UnOp {
                operator,
                operand: Box::new(lhs),
            }
            .into_expr(end.saturating_sub(1), end, range))
        }
    }
}

fn parse_infix_op(
    data: &mut ParserData,
    lhs: HIRExpression,
    op: InfixOp,
    r_bp: u8,
) -> CHLResult<HIRExpression> {
    match op {
        InfixOp::Ternary => {
            data.change_comma_mode(true);
            let then_branch = parse_expr(data);
            data.pop_comma_mode();
            let then_branch = then_branch?;
            assert_token_matches!(data.tokens, punctuator!(Colon), "':'");
            let else_branch = parse_expr_bp(data, r_bp, TypePosition::Expression)?;
            let range = lhs.range.cover(&else_branch.range);
            let end = data.tokens.index;
            Ok(HIRExprKind::Ternary {
                condition: Box::new(lhs),
                then_branch: Box::new(then_branch),
                else_branch: Box::new(else_branch),
            }
            .into_expr(end.saturating_sub(1), end, range))
        }
        InfixOp::BinOp(op) => {
            let position = if matches!(op, HIRBinOp::As) {
                TypePosition::AsTarget
            } else {
                TypePosition::Expression
            };
            let rhs = parse_expr_bp(data, r_bp, position)?;
            let range = lhs.range.cover(&rhs.range);
            let end = data.tokens.index;
            Ok(HIRExprKind::BinOp {
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                op,
            }
            .into_expr(end.saturating_sub(1), end, range))
        }
    }
}

fn parse_call(data: &mut ParserData, callee: HIRExpression) -> CHLResult<HIRExpression> {
    let start_index = data.tokens.index;
    let args = parse_args(data)?;
    let range = callee
        .range
        .cover(&data.token_range(start_index, data.tokens.index));
    Ok(HIRExprKind::Call {
        callee: Box::new(callee),
        args,
    }
    .into_expr(start_index, data.tokens.index, range))
}

pub(crate) fn parse_argument(data: &mut ParserData) -> CHLResult<HIRExpression> {
    let start_index = data.tokens.index;
    if try_next!(data.tokens, operator!(Access)) {
        if let Some(name) = try_parse_simple_identifier(&mut data.tokens) {
            assert_token_matches!(data.tokens, TokenKind::Assignment(None), "'='");
            let value = parse_argument_value(data)?;
            return Ok(HIRExprKind::NamedArgument {
                name,
                value: Box::new(value),
            }
            .into_expr(
                start_index,
                data.tokens.index,
                data.token_range(start_index, data.tokens.index),
            ));
        }
        data.tokens.back();
    }
    parse_argument_value(data)
}

fn parse_argument_value(data: &mut ParserData) -> CHLResult<HIRExpression> {
    let start = data.tokens.index;
    if !data.c_mode
        && !data.in_include()
        && matches!(
            data.tokens.slice.get(start..start + 2),
            Some([hole, colon])
                if matches!(hole.kind, keyword!(Hole)) && matches!(colon.kind, punctuator!(Colon))
        )
    {
        data.tokens.index += 2;
        let Some(name) = try_parse_simple_identifier(&mut data.tokens) else {
            return parse_point_error(
                &data.tokens,
                &EXPECTED_SYNTAX,
                ("a hole binding name".into(), None),
            );
        };
        return Ok(data.expr_from(start, HIRExprKind::HoleBinding(name)));
    }
    parse_expr(data)
}

fn is_va_arg_callee(expression: &HIRExpression) -> bool {
    matches!(
        &expression.kind,
        HIRExprKind::Identifier { name } if name.root_name_ref().is_some_and(|name| matches!(name.as_str(), "va_arg" | "__builtin_va_arg"))
    )
}

fn parse_va_arg_call(data: &mut ParserData, callee: HIRExpression) -> CHLResult<HIRExpression> {
    assert_token_matches!(data.tokens, punctuator!(OpenParen), "'('");
    data.change_comma_mode(false);
    let list = parse_expr(data)?;
    data.pop_comma_mode();
    assert_token_matches!(data.tokens, operator!(Comma), "','");
    let (_, ty, _) = parse_typed_declarator(data, TagScope::Module)?;
    assert_token_matches!(data.tokens, punctuator!(CloseParen), "')'");

    let end = data.tokens.index;
    let range = callee
        .range
        .cover(&data.token_range(end.saturating_sub(1), end));
    Ok(HIRExprKind::VaArg {
        list: Box::new(list),
        ty,
    }
    .into_expr(end.saturating_sub(1), end, range))
}

pub(crate) fn parse_pattern(data: &mut ParserData) -> CHLResult<HIRPattern> {
    let negative = try_next!(data.tokens, operator!(Minus));
    match peek_next_kind!(data.tokens)? {
        TokenKind::IntLiteral(literal) => {
            let magnitude = i128::from(literal.magnitude);
            let value = if negative { -magnitude } else { magnitude };
            data.tokens.next();
            Ok(HIRPattern::Integer(value))
        }

        _ if negative => parse_point_error(
            &data.tokens,
            &EXPECTED_SYNTAX,
            (
                "an integer literal".into(),
                Some("after '-' in a pattern".into()),
            ),
        ),

        TokenKind::FloatLiteral(literal) => {
            let value = literal.value;
            data.tokens.next();
            Ok(HIRPattern::Float(FloatWrapper::from(value)))
        }

        specifier!(Const) | intrinsic!(Auto) => {
            let start_index = data.tokens.index;
            let is_const = try_next!(data.tokens, specifier!(Const));
            assert_token_matches!(data.tokens, intrinsic!(Auto), "'auto'");
            let is_reference = try_next!(data.tokens, operator!(Ampersand));

            let mode = match (is_const, is_reference) {
                (false, false) => HIRBindingMode::Owned,
                (false, true) => HIRBindingMode::Reference,
                (true, true) => HIRBindingMode::ConstReference,
                (true, false) => {
                    return parse_point_error(
                        &data.tokens,
                        &EXPECTED_SYNTAX,
                        (
                            "'&'".into(),
                            Some("after 'const auto' in a binding pattern".into()),
                        ),
                    );
                }
            };

            let Some(name) = try_parse_simple_identifier(&mut data.tokens) else {
                return parse_point_error(
                    &data.tokens,
                    &EXPECTED_SYNTAX,
                    ("a binding name".into(), Some("after 'auto'".into())),
                );
            };

            Ok(HIRPattern::Binding {
                name,
                mode,
                span: data.token_range(start_index, data.tokens.index),
            })
        }

        keyword!(Hole) => {
            data.tokens.next();
            if !try_next!(data.tokens, operator!(ScopeRes)) {
                return Ok(HIRPattern::Wildcard);
            }
            let Some(name) = try_parse_simple_identifier(&mut data.tokens) else {
                return parse_point_error(
                    &data.tokens,
                    &EXPECTED_SYNTAX,
                    ("a variant name".into(), None),
                );
            };
            parse_variant_pattern(data, None, name)
        }

        TokenKind::Identifier(_) => {
            let start_index = data.tokens.index;
            let Some(path) = try_parse_qualified_name(&mut data.tokens)? else {
                unreachable!()
            };
            let end = data.tokens.index;
            if !peek_kind!(data.tokens, punctuator!(OpenParen)) {
                let kind = HIRExprKind::Identifier { name: path };
                return Ok(HIRPattern::Value(data.expr_from(start_index, kind)));
            }

            let scoped = matches!(
                application_suffix(&data.tokens, end),
                Some(operator!(ScopeRes))
            );
            let (sum, name, qualifier_end) = if scoped {
                let args = parse_args(data)?;
                let end = data.tokens.index;
                assert_token_matches!(data.tokens, operator!(ScopeRes), "'::' after the sum type");
                let Some(name) = try_parse_simple_identifier(&mut data.tokens) else {
                    return parse_point_error(
                        &data.tokens,
                        &EXPECTED_SYNTAX,
                        ("a variant name".into(), None),
                    );
                };
                (Some((path, Some(args))), name, end)
            } else {
                let sum = path
                    .namespace
                    .parent_and_name()
                    .map(|(namespace, name)| (QualifiedName::new(namespace, name), None));
                (sum, path.name, end)
            };

            let qualifier = sum.map(|(name, args)| {
                let range = data.token_range(start_index, qualifier_end);
                let kind = HIRTypeKind::Identifier {
                    name,
                    lookup: HIRTypeLookup::Standard,
                    args,
                };
                let ty = kind.to_type().with_range(range.clone());
                Box::new(HIRExprKind::Type(ty).into_expr(start_index, qualifier_end, range))
            });
            parse_variant_pattern(data, qualifier, name)
        }

        _ => parse_point_error(
            &data.tokens,
            &EXPECTED_SYNTAX,
            ("a pattern value".into(), None),
        ),
    }
}

fn note_pattern_binding(data: &mut ParserData, pattern: &HIRPattern) {
    match pattern {
        HIRPattern::Binding { name, .. } => data.note_local_name(name.clone(), LocalName::Value),
        HIRPattern::Variant {
            inner: Some(inner), ..
        } => note_pattern_binding(data, inner),
        _ => {}
    }
}

fn parse_variant_pattern(
    data: &mut ParserData,
    qualifier: Option<Box<HIRExpression>>,
    name: CHLIdent,
) -> CHLResult<HIRPattern> {
    assert_token_matches!(
        data.tokens,
        punctuator!(OpenParen),
        "'(' after the variant name"
    );
    let inner = if try_next!(data.tokens, punctuator!(CloseParen)) {
        None
    } else {
        let inner = parse_pattern(data)?;
        assert_token_matches!(data.tokens, punctuator!(CloseParen), "')'");
        Some(Box::new(inner))
    };

    Ok(HIRPattern::Variant {
        qualifier,
        name,
        inner,
    })
}

fn parse_primary(data: &mut ParserData, position: TypePosition) -> CHLResult<HIRExpression> {
    let start_index = data.tokens.index;
    let as_target = matches!(position, TypePosition::AsTarget);

    if !data.c_mode && !data.in_include() && starts_type(data, position)? {
        let type_start = data.tokens.index;
        let ty = if as_target {
            let (base, _) = parse_declaration_head(data, TagScope::Value)?;
            parse_declarator(data, &base, TagScope::Value, DeclaratorKind::AsTarget)?.1
        } else {
            parse_abstract_type(data, TagScope::Value)?
        };
        if peek_kind!(data.tokens, identifier!()) {
            return parse_point_error(
                &data.tokens,
                &INVALID_CONTEXT,
                ("declarations".into(), "expressions".into()),
            );
        }

        return Ok(HIRExprKind::Type(ty).into_expr(
            type_start,
            data.tokens.index,
            data.token_range(type_start, data.tokens.index),
        ));
    }

    let kind = match &next_kind!(data.tokens)? {
        TokenKind::IntLiteral(literal) => HIRExprKind::IntLiteral {
            magnitude: literal.magnitude,
            base: literal.base,
            suffix: literal.suffix,
        },
        TokenKind::FloatLiteral(literal) => HIRExprKind::FloatLiteral {
            suffix: literal.suffix,
            val: literal.value.into(),
        },
        TokenKind::StringLiteral(value) => HIRExprKind::StringLiteral {
            val: value.clone(),
            c_mode: data.c_mode || data.in_include(),
        },

        operator!(DoubleAmpersand) => {
            let Some(name) = try_parse_simple_identifier(&mut data.tokens) else {
                return parse_point_error(
                    &data.tokens,
                    &EXPECTED_SYNTAX,
                    ("a label".into(), Some("after '&&'".into())),
                );
            };
            HIRExprKind::LabelAddress { name }
        }

        TokenKind::Operator(OperatorType::Access) => {
            if !try_next!(data.tokens, punctuator!(OpenBrace)) {
                return parse_point_error(
                    &data.tokens,
                    &EXPECTED_SYNTAX,
                    ("'{'".into(), Some("after '.'".into())),
                );
            }

            data.tokens.back();
            parse_expression_block(data)?.kind
        }

        TokenKind::Operator(OperatorType::Bar) => {
            let mut params = Vec::new();
            loop {
                let param_start = data.tokens.index;
                let (Some(name), ty, _) = parse_typed_declarator(data, TagScope::Module)? else {
                    let expected = (
                        "a typed closure parameter".into(),
                        Some("such as 'auto value'".into()),
                    );
                    return parse_point_error(&data.tokens, &EXPECTED_SYNTAX, expected);
                };
                let range = data.token_range(param_start, data.tokens.index);
                params.push(HIRClosureParam { name, ty, range });

                if try_next!(data.tokens, operator!(Bar)) {
                    break;
                }
                assert_token_matches!(data.tokens, operator!(Comma), "',' or '|'");
            }

            let body = data.with_name_scope(|data| {
                for parameter in &params {
                    data.note_local_name(parameter.name.clone(), LocalName::Value);
                }
                if peek_kind!(data.tokens, keyword!(Then)) {
                    let index = data.tokens.index;
                    if !data.then_in_block(index) {
                        return parse_point_error(
                            &data.tokens,
                            &EXPECTED_SYNTAX,
                            (
                                "a continuation in an enclosing block".into(),
                                Some("at 'then'".into()),
                            ),
                        );
                    }
                    data.tokens.next();
                    Ok(data.expr_from(index, HIRExprKind::Then))
                } else if try_next!(data.tokens, punctuator!(ThickArrow)) {
                    data.change_comma_mode(false);
                    let body = parse_expr(data);
                    data.pop_comma_mode();
                    body
                } else {
                    parse_point_error(
                        &data.tokens,
                        &EXPECTED_SYNTAX,
                        ("'=>' or 'then'".into(), Some("after closure parameters".into())),
                    )
                }
            })?;

            HIRExprKind::Closure {
                params,
                body: Box::new(body),
            }
        }

        TokenKind::Intrinsic(_) => HIRExprKind::Identifier {
            name: QualifiedName::new_raw(parse_intrinsic(&mut data.back().tokens)?),
        },
        TokenKind::CompilerIdentifier(ident) => {
            let ident = ident.clone();
            data.back();
            return parse_at_intrinsic_expr(data, ident.as_str(), start_index);
        }
        TokenKind::Identifier(_) => {
            data.back();

            let expr = parse_expr_identifier(data)?;

            if is_va_arg_callee(&expr)
                && data.tokens.peek().is_some_and(|token| {
                    matches!(token.kind, TokenKind::Punctuator(PunctuatorType::OpenParen))
                })
            {
                return parse_va_arg_call(data, expr);
            }

            if try_next!(data.tokens, TokenKind::Identifier(_)) {
                return parse_underline_error(&UNRESOLVED_VARIABLE_TYPE, (), expr.token_range());
            }

            expr.kind
        }

        keyword!(Hole) => {
            data.back();
            parse_expr_identifier(data)?.kind
        }

        TokenKind::Keyword(keyword) => {
            let keyword = *keyword;
            parse_keyword_expr(data, keyword)?.kind
        }

        TokenKind::Punctuator(PunctuatorType::OpenParen)
            if try_next!(data.tokens, punctuator!(CloseParen)) =>
        {
            HIRExprKind::Void
        }
        TokenKind::Punctuator(PunctuatorType::OpenParen) => {
            data.change_comma_mode(true);
            let expr = parse_expr(data)?;
            data.pop_comma_mode();

            assert_token_matches!(
                data.tokens,
                TokenKind::Punctuator(PunctuatorType::CloseParen),
                "')'"
            );

            match expr.kind {
                HIRExprKind::BinOp {
                    lhs,
                    rhs,
                    op: HIRBinOp::Comma,
                } => HIRExprKind::BinOp {
                    lhs,
                    rhs,
                    op: HIRBinOp::GroupedComma,
                },
                kind => kind,
            }
        }

        TokenKind::Punctuator(PunctuatorType::OpenBrace) => {
            data.tokens.back();
            parse_structured_initialization(data)?.kind
        }

        _ => {
            data.back();
            return parse_point_error(
                &data.tokens,
                &EXPECTED_SYNTAX,
                ("an expression value".into(), None),
            );
        }
    };

    Ok(kind.into_expr(
        start_index,
        data.tokens.index,
        data.token_range(start_index, data.tokens.index),
    ))
}

fn parse_expr_identifier(data: &mut ParserData) -> CHLResult<HIRExpression> {
    let start_index = data.tokens.index;
    if try_next!(data.tokens, keyword!(Hole)) {
        let members = match try_next!(data.tokens, operator!(ScopeRes)) {
            true => match try_parse_qualified_name(&mut data.tokens)? {
                Some(name) => [name.namespace.segments(), &[name.name]].concat(),
                None => {
                    return parse_point_error(
                        &data.tokens,
                        &EXPECTED_SYNTAX,
                        ("a member after '_::'".into(), None),
                    );
                }
            },
            false => Vec::new(),
        };
        return Ok(scope_access(data, HIRExprKind::Hole, members, start_index));
    }

    let Some(name) = try_parse_qualified_name(&mut data.tokens)? else {
        return parse_point_error(&data.tokens, &EXPECTED_SYNTAX, ("an identifier".into(), None));
    };
    let range = data.token_range(start_index, data.tokens.index);

    let mut path = name.namespace.segments().to_vec();
    path.push(name.name.clone());

    let head = QualifiedName::root(path[0].clone());
    if path.len() == 1
        || !matches!(
            data.local_name(&head),
            Some(LocalName::Type | LocalName::Inferred)
        )
    {
        return Ok(HIRExprKind::Identifier { name }.into_expr(
            start_index,
            data.tokens.index,
            range,
        ));
    }
    let base = HIRExprKind::Type(
        HIRTypeKind::Identifier {
            name: head,
            lookup: HIRTypeLookup::Standard,
            args: None,
        }
        .to_type()
        .with_range(range),
    );
    Ok(scope_access(data, base, path.split_off(1), start_index))
}

fn scope_access(
    data: &ParserData,
    base: HIRExprKind,
    members: Vec<CHLIdent>,
    start_index: usize,
) -> HIRExpression {
    let range = data.token_range(start_index, data.tokens.index);
    members.into_iter().fold(
        base.into_expr(start_index, data.tokens.index, range.clone()),
        |base, member| {
            HIRExprKind::ScopeAccess {
                base: Box::new(base),
                member,
            }
            .into_expr(start_index, data.tokens.index, range.clone())
        },
    )
}

pub(crate) fn parse_keyword_expr(
    data: &mut ParserData,
    keyword_type: KeywordType,
) -> CHLResult<HIRExpression> {
    let start_index = data.tokens.index - 1;

    match keyword_type {
        KeywordType::True => Ok(HIRExprKind::BoolLiteral(true)),
        KeywordType::False => Ok(HIRExprKind::BoolLiteral(false)),

        KeywordType::Sizeof | KeywordType::Alignof => {
            assert_token_matches!(
                data.tokens,
                TokenKind::Punctuator(PunctuatorType::OpenParen),
                "'('"
            );

            let return_type = if starts_type(data, TypePosition::Expression)? {
                let ty = parse_abstract_type(data, TagScope::Module)?;

                match keyword_type {
                    KeywordType::Sizeof => HIRExprKind::SizeOfType { ty },
                    KeywordType::Alignof => HIRExprKind::AlignOfType { ty },
                    _ => unreachable!(),
                }
            } else {
                let expr = parse_expr(data)?;

                match keyword_type {
                    KeywordType::Sizeof => HIRExprKind::SizeOfExpr {
                        expr: Box::new(expr),
                    },
                    KeywordType::Alignof => HIRExprKind::AlignOfExpr {
                        expr: Box::new(expr),
                    },
                    _ => unreachable!(),
                }
            };

            assert_token_matches!(
                data.tokens,
                TokenKind::Punctuator(PunctuatorType::CloseParen),
                "')'"
            );

            Ok(return_type)
        }

        KeywordType::Offsetof => {
            assert_token_matches!(data.tokens, punctuator!(OpenParen), "'('");
            let (None, ty, _) = parse_typed_declarator(data, TagScope::Module)? else {
                return parse_point_error(
                    &data.tokens,
                    &EXPECTED_SYNTAX,
                    ("an unnamed type".into(), Some("in offsetof".into())),
                );
            };
            assert_token_matches!(data.tokens, operator!(Comma), "','");

            assert_token_matches!(data.tokens, identifier!(name), "a member name");
            let mut member = vec![HIRMemberDesignator::Field(CHLIdent::new(name.clone()))];
            loop {
                if try_next!(data.tokens, operator!(Access)) {
                    assert_token_matches!(data.tokens, identifier!(name), "a member name");
                    member.push(HIRMemberDesignator::Field(CHLIdent::new(name.clone())));
                } else if try_next!(data.tokens, punctuator!(OpenBracket)) {
                    data.change_comma_mode(true);
                    let index = parse_expr(data);
                    data.pop_comma_mode();
                    member.push(HIRMemberDesignator::Index(Box::new(index?)));
                    assert_token_matches!(data.tokens, punctuator!(CloseBracket), "']'");
                } else {
                    break;
                }
            }
            assert_token_matches!(data.tokens, punctuator!(CloseParen), "')'");

            Ok(HIRExprKind::OffsetOf { ty, member })
        }

        KeywordType::Return => {
            let value = if peek_kind!(data.tokens, punctuator!(Semicolon)) {
                None
            } else {
                Some(Box::new(parse_expr(data)?))
            };

            Ok(HIRExprKind::Return { value })
        }

        KeywordType::Yield => {
            let value = if peek_kind!(data.tokens, punctuator!(Semicolon)) {
                None
            } else {
                Some(Box::new(parse_expr(data)?))
            };

            Ok(HIRExprKind::Yield { value })
        }

        KeywordType::Match => {
            assert_token_matches!(data.tokens, punctuator!(OpenParen), "'('");
            let expr = parse_expr(data)?;
            assert_token_matches!(data.tokens, punctuator!(CloseParen), "')'");
            assert_token_matches!(data.tokens, punctuator!(OpenBrace), "'{'");

            let mut arms = Vec::new();

            data.change_comma_mode(false);

            while !try_next!(data.tokens, punctuator!(CloseBrace)) {
                if matches!(
                    peek_next_kind!(data.tokens)?,
                    TokenKind::Keyword(KeywordType::Default)
                ) {
                    return parse_point_error(&data.tokens, &MATCH_DEFAULT, ());
                }

                let value = parse_pattern(data)?;
                assert_token_matches!(data.tokens, punctuator!(ThickArrow), "'=>'");
                let body = data.with_name_scope(|data| {
                    note_pattern_binding(data, &value);
                    parse_expr(data)
                })?;
                arms.push((value, body));

                if !try_next!(data.tokens, operator!(Comma))
                    && !peek_kind!(data.tokens, punctuator!(CloseBrace))
                {
                    return parse_point_error(
                        &data.tokens,
                        &EXPECTED_SYNTAX,
                        ("','".into(), Some("after a match arm".into())),
                    );
                }
            }

            data.pop_comma_mode();

            Ok(HIRExprKind::Match {
                condition: Box::new(expr),
                arms,
            })
        }

        KeywordType::Comptime | KeywordType::Emit => {
            if keyword_type == KeywordType::Emit {
                assert_token_matches!(data.tokens, punctuator!(Dollar), "'$' after 'emit'");
            }
            data.change_comma_mode(false);
            let expr = parse_expr(data);
            data.pop_comma_mode();

            let expr = Box::new(expr?);
            Ok(match keyword_type {
                KeywordType::Comptime => HIRExprKind::Comptime { expr },
                _ => HIRExprKind::Emit {
                    expr,
                    qualifier: DeclaredContextuality::Implicit,
                },
            })
        }
        _ => {
            data.tokens.back();

            return parse_point_error(&data.tokens, &UNEXPECTED_TOKEN, (None, None));
        }
    }
    .map(|e| {
        e.into_expr(
            start_index,
            data.tokens.index,
            data.token_range(start_index, data.tokens.index),
        )
    })
}

fn parse_structured_initialization(data: &mut ParserData) -> CHLResult<HIRExpression> {
    let init_index = data.tokens.index;
    assert_token_matches!(
        data.tokens,
        TokenKind::Punctuator(PunctuatorType::OpenBrace),
        "'{'"
    );

    let mut inits = Vec::new();

    while !try_next!(
        data.tokens,
        TokenKind::Punctuator(PunctuatorType::CloseBrace)
    ) {
        let field_name = if try_next!(data.tokens, TokenKind::Operator(OperatorType::Access)) {
            assert_token_matches!(data.tokens, identifier!(field_name), "a field name");
            let field_name = field_name.clone();
            assert_token_matches!(data.tokens, TokenKind::Assignment(None), "'='");
            Some(field_name)
        } else {
            None
        };

        data.change_comma_mode(false);
        let val = parse_expr(data)?;
        data.pop_comma_mode();

        inits.push(HIRInitIndex {
            name: field_name,
            value: val,
            index: 0,
        });

        if !try_next!(data.tokens, operator!(Comma)) {
            assert_token_matches!(data.tokens, punctuator!(CloseBrace), "'}'");
            break;
        }
    }

    Ok(HIRExprKind::InitializerList { indices: inits }.into_expr(
        init_index,
        data.tokens.index,
        data.token_range(init_index, data.tokens.index),
    ))
}
