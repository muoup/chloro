use super::types::TagScope;
use crate::parse::ParserData;
use crate::{next_kind, try_next};
use chl_hir::ast::expression::{HIRBinOp, HIRUnOp};
use chl_hir::ast::types::{DeclaredContextuality, PointerKind};
use chl_log::CHLResult;
use chl_tokens::token::{OperatorType, TokenKind};
use chl_tokens::{keyword, operator, punctuator};

use crate::parse::types::{TypePosition, parse_abstract_type, starts_type};

pub(crate) const EMIT_RBP: u8 = 29;

pub(crate) enum PostfixOp {
    UnOp(HIRUnOp),
    Is,
    Call,
    Index,
    Access { indirect: bool },
    ScopeAccess,
}

pub(crate) enum InfixOp {
    BinOp(HIRBinOp),
    Ternary,
}

pub(crate) fn prefix_rbp(op: &HIRUnOp) -> u8 {
    match op {
        HIRUnOp::Move => 31,
        HIRUnOp::ExplicitCast(_) => 27,
        _ => 29,
    }
}

pub(crate) fn parse_prefix_unop(
    data: &mut ParserData,
    allow_cast: bool,
) -> CHLResult<Option<HIRUnOp>> {
    Ok(match &next_kind!(data.tokens)? {
        TokenKind::Operator(op) => match op {
            OperatorType::Ampersand => {
                let kind = if data.c_mode || data.in_include() {
                    PointerKind::Standard
                } else {
                    PointerKind::Ref
                };
                Some(HIRUnOp::AddressOf(kind))
            }
            OperatorType::Asterisk => Some(HIRUnOp::Dereference),
            OperatorType::Increment => Some(HIRUnOp::PreIncrement(1)),
            OperatorType::Decrement => Some(HIRUnOp::PreIncrement(-1)),
            OperatorType::Minus => Some(HIRUnOp::Negative),
            OperatorType::Exclamation => Some(HIRUnOp::LNot),
            OperatorType::Tilda => Some(HIRUnOp::BNot),
            OperatorType::Move => Some(HIRUnOp::Move),

            _ => {
                data.tokens.back();
                None
            }
        },

        punctuator!(OpenParen) if allow_cast => {
            let pre_index = data.tokens.index - 1;

            if !starts_type(data, TypePosition::Cast)? {
                data.tokens.index = pre_index;
                return Ok(None);
            }

            let Ok(ty) = parse_abstract_type(data, TagScope::Module) else {
                data.tokens.index = pre_index;
                return Ok(None);
            };

            if !matches!(
                data.tokens.next().map(|t| &t.kind),
                Some(punctuator!(CloseParen))
            ) {
                data.tokens.index = pre_index;
                return Ok(None);
            }

            if matches!(
                data.tokens.peek().map(|token| &token.kind),
                Some(
                    punctuator!(Semicolon)
                        | punctuator!(CloseParen)
                        | punctuator!(CloseBracket)
                        | punctuator!(CloseBrace)
                        | operator!(Comma)
                        | operator!(ScopeRes)
                )
            ) {
                data.tokens.index = pre_index;
                return Ok(None);
            }

            Some(HIRUnOp::ExplicitCast(ty))
        }

        _ => {
            data.tokens.back();
            None
        }
    })
}

pub(crate) fn peek_postfix(data: &ParserData) -> Option<(u8, PostfixOp)> {
    let token = data.tokens.peek()?;
    match &token.kind {
        operator!(ScopeRes) => Some((32, PostfixOp::ScopeAccess)),
        punctuator!(OpenParen) => Some((30, PostfixOp::Call)),
        punctuator!(OpenBracket) => Some((30, PostfixOp::Index)),
        operator!(Access) => Some((30, PostfixOp::Access { indirect: false })),
        operator!(Arrow) => Some((30, PostfixOp::Access { indirect: true })),
        operator!(Increment) => Some((30, PostfixOp::UnOp(HIRUnOp::PostIncrement(1)))),
        operator!(Decrement) => Some((30, PostfixOp::UnOp(HIRUnOp::PostIncrement(-1)))),
        operator!(Exclamation) if !data.c_mode => Some((30, PostfixOp::UnOp(HIRUnOp::Escape))),
        operator!(Is) => Some((26, PostfixOp::Is)),
        _ => None,
    }
}

fn op_to_binop(op: OperatorType) -> Option<HIRBinOp> {
    Some(match op {
        OperatorType::Plus => HIRBinOp::Add,
        OperatorType::Minus => HIRBinOp::Subtract,
        OperatorType::Asterisk => HIRBinOp::Multiply,
        OperatorType::Slash => HIRBinOp::Divide,
        OperatorType::Percent => HIRBinOp::Modulus,

        OperatorType::Comma => HIRBinOp::Comma,

        OperatorType::Equal => HIRBinOp::Equal,
        OperatorType::NotEqual => HIRBinOp::NotEqual,
        OperatorType::Less => HIRBinOp::Less,
        OperatorType::Greater => HIRBinOp::Greater,
        OperatorType::LessEqual => HIRBinOp::LessEqual,
        OperatorType::GreaterEqual => HIRBinOp::GreaterEqual,
        OperatorType::LShift => HIRBinOp::LShift,
        OperatorType::RShift => HIRBinOp::RShift,

        OperatorType::Ampersand => HIRBinOp::BitAnd,
        OperatorType::Bar => HIRBinOp::BitOr,
        OperatorType::Caret => HIRBinOp::BitXor,
        OperatorType::DoubleBar => HIRBinOp::LOr,
        OperatorType::DoubleAmpersand => HIRBinOp::LAnd,

        OperatorType::Pipe => HIRBinOp::Pipe {
            index: 0,
            emit: None,
        },
        OperatorType::BackwardPipe => HIRBinOp::BackwardPipe,

        _ => return None,
    })
}

fn infix_bp(op: &HIRBinOp) -> (u8, u8) {
    match op {
        HIRBinOp::Comma | HIRBinOp::GroupedComma => (2, 3),
        HIRBinOp::Assign(_) => (4, 4),
        HIRBinOp::LOr => (8, 9),
        HIRBinOp::LAnd => (10, 11),
        HIRBinOp::BitOr | HIRBinOp::Equal | HIRBinOp::NotEqual => (12, 13),
        HIRBinOp::BitXor => (14, 15),
        HIRBinOp::BitAnd => (16, 17),
        HIRBinOp::Less | HIRBinOp::Greater | HIRBinOp::LessEqual | HIRBinOp::GreaterEqual => {
            (18, 19)
        }
        HIRBinOp::LShift | HIRBinOp::RShift => (20, 21),
        HIRBinOp::Add | HIRBinOp::Subtract => (22, 23),
        HIRBinOp::Multiply | HIRBinOp::Divide | HIRBinOp::Modulus => (24, 25),
        HIRBinOp::As => (26, 27),
        HIRBinOp::Pipe { .. } | HIRBinOp::BackwardPipe => (28, 29),
        HIRBinOp::Access { .. } | HIRBinOp::MethodCall | HIRBinOp::ArrayIndex => (30, 31),
    }
}

pub(crate) fn next_infix(data: &mut ParserData, min_bp: u8) -> Option<(u8, InfixOp)> {
    let saved = data.tokens.index;
    let kind = data.tokens.next()?.kind.clone();

    let (bp, op) = match kind {
        punctuator!(QuestionMark) => ((6, 6), InfixOp::Ternary),
        keyword!(As) if !data.c_mode && !data.in_include() => {
            (infix_bp(&HIRBinOp::As), InfixOp::BinOp(HIRBinOp::As))
        }
        TokenKind::Operator(OperatorType::Comma) => {
            if !data.get_comma_mode() {
                data.tokens.index = saved;
                return None;
            }
            (infix_bp(&HIRBinOp::Comma), InfixOp::BinOp(HIRBinOp::Comma))
        }
        TokenKind::Operator(OperatorType::Greater) => {
            let op = if data
                .tokens
                .peek()
                .is_some_and(|next| matches!(next.kind, operator!(Greater)))
            {
                data.tokens.next();
                HIRBinOp::RShift
            } else {
                HIRBinOp::Greater
            };
            (infix_bp(&op), InfixOp::BinOp(op))
        }
        TokenKind::Operator(OperatorType::Less) => {
            let op = if data
                .tokens
                .peek()
                .is_some_and(|next| matches!(next.kind, operator!(Less)))
            {
                data.tokens.next();
                HIRBinOp::LShift
            } else {
                HIRBinOp::Less
            };
            (infix_bp(&op), InfixOp::BinOp(op))
        }
        TokenKind::Operator(OperatorType::Pipe) => {
            let bp = infix_bp(&HIRBinOp::Pipe {
                index: 0,
                emit: None,
            });
            if bp.0 < min_bp {
                data.tokens.index = saved;
                return None;
            }
            let index = data.tokens.index;
            let index = match (
                data.tokens.slice.get(index).map(|token| &token.kind),
                data.tokens.slice.get(index + 1).map(|token| &token.kind),
                data.tokens.slice.get(index + 2).map(|token| &token.kind),
            ) {
                (
                    Some(punctuator!(OpenParen)),
                    Some(TokenKind::IntLiteral(literal)),
                    Some(punctuator!(CloseParen)),
                ) => {
                    data.tokens.index = index + 3;
                    literal.magnitude as u32
                }
                _ => 0,
            };
            let emit = if data.c_mode || data.in_include() {
                None
            } else {
                take_emit(data)
            };
            return Some((bp.1, InfixOp::BinOp(HIRBinOp::Pipe { index, emit })));
        }
        TokenKind::Operator(op) => {
            let Some(op) = op_to_binop(op) else {
                data.tokens.index = saved;
                return None;
            };
            (infix_bp(&op), InfixOp::BinOp(op))
        }
        TokenKind::Assignment(op) => {
            let op = match op {
                Some(op) => match op_to_binop(op) {
                    Some(op) => Some(Box::new(op)),
                    None => {
                        data.tokens.index = saved;
                        return None;
                    }
                },
                None => None,
            };
            let binop = HIRBinOp::Assign(op);
            (infix_bp(&binop), InfixOp::BinOp(binop))
        }
        _ => {
            data.tokens.index = saved;
            return None;
        }
    };

    if bp.0 < min_bp {
        data.tokens.index = saved;
        return None;
    }

    Some((bp.1, op))
}

pub(super) fn qualifier(data: &mut ParserData) -> DeclaredContextuality {
    if try_next!(data.tokens, operator!(Minus)) {
        DeclaredContextuality::Independent
    } else if try_next!(data.tokens, operator!(Plus)) {
        DeclaredContextuality::Contextual
    } else {
        DeclaredContextuality::Implicit
    }
}

pub(crate) fn take_emit(data: &mut ParserData) -> Option<DeclaredContextuality> {
    let start = data.tokens.index;
    let mode = qualifier(data);
    if try_next!(data.tokens, keyword!(Emit)) {
        Some(mode)
    } else {
        data.tokens.index = start;
        None
    }
}
