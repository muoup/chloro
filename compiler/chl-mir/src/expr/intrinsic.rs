use std::fmt::{self, Display, Formatter};

use crate::{
    ty::MIRTypeID,
    value::{MIRPlaceID, MIRTarget, MIRValue},
};

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntUnOp {
    INT_NEG,
    INT_LNOT,
    INT_BNOT,
}

impl IntUnOp {
    pub const fn name(self) -> &'static str {
        match self {
            Self::INT_NEG => "int.neg",
            Self::INT_LNOT => "int.l_not",
            Self::INT_BNOT => "int.b_not",
        }
    }
}

impl Display for IntUnOp {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::INT_NEG => "-",
            Self::INT_LNOT => "!",
            Self::INT_BNOT => "~",
        })
    }
}

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntBinOp {
    INT_ADD,
    INT_SUB,
    INT_UMUL,
    INT_SMUL,
    INT_UDIV,
    INT_SDIV,
    INT_UMOD,
    INT_SMOD,
    INT_EQ,
    INT_NEQ,
    INT_ULT,
    INT_SLT,
    INT_ULE,
    INT_SLE,
    INT_UGT,
    INT_SGT,
    INT_UGE,
    INT_SGE,
    INT_BAND,
    INT_BOR,
    INT_BXOR,
    INT_LSHIFT,
    INT_ARSHIFT,
    INT_LRSHIFT,
}

impl IntBinOp {
    pub const fn name(self) -> &'static str {
        match self {
            Self::INT_ADD => "int.add",
            Self::INT_SUB => "int.sub",
            Self::INT_UMUL => "int.u_mul",
            Self::INT_SMUL => "int.s_mul",
            Self::INT_UDIV => "int.u_div",
            Self::INT_SDIV => "int.s_div",
            Self::INT_UMOD => "int.u_mod",
            Self::INT_SMOD => "int.s_mod",
            Self::INT_EQ => "int.eq",
            Self::INT_NEQ => "int.neq",
            Self::INT_ULT => "int.u_lt",
            Self::INT_SLT => "int.s_lt",
            Self::INT_ULE => "int.u_le",
            Self::INT_SLE => "int.s_le",
            Self::INT_UGT => "int.u_gt",
            Self::INT_SGT => "int.s_gt",
            Self::INT_UGE => "int.u_ge",
            Self::INT_SGE => "int.s_ge",
            Self::INT_BAND => "int.b_and",
            Self::INT_BOR => "int.b_or",
            Self::INT_BXOR => "int.b_xor",
            Self::INT_LSHIFT => "int.l_shift",
            Self::INT_ARSHIFT => "int.ar_shift",
            Self::INT_LRSHIFT => "int.lr_shift",
        }
    }
}

impl Display for IntBinOp {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::INT_ADD => "+",
            Self::INT_SUB => "-",
            Self::INT_UMUL => "*",
            Self::INT_SMUL => "i*",
            Self::INT_UDIV => "u/",
            Self::INT_SDIV => "i/",
            Self::INT_UMOD => "u%",
            Self::INT_SMOD => "i%",
            Self::INT_LSHIFT => "<<",
            Self::INT_ARSHIFT => "a>>",
            Self::INT_LRSHIFT => "l>>",
            Self::INT_BAND => "&",
            Self::INT_BOR => "|",
            Self::INT_BXOR => "^",
            Self::INT_EQ => "==",
            Self::INT_NEQ => "!=",
            Self::INT_SLT => "<",
            Self::INT_SGT => ">",
            Self::INT_SLE => "<=",
            Self::INT_SGE => ">=",
            Self::INT_ULT => "(u) <",
            Self::INT_UGT => "(u) >",
            Self::INT_ULE => "(u) <=",
            Self::INT_UGE => "(u) >=",
        })
    }
}

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FloatUnOp {
    FLOAT_NEG,
}

impl FloatUnOp {
    pub const fn name(self) -> &'static str {
        match self {
            Self::FLOAT_NEG => "float.neg",
        }
    }
}

impl Display for FloatUnOp {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FLOAT_NEG => "-",
        })
    }
}

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FloatBinOp {
    FLOAT_ADD,
    FLOAT_SUB,
    FLOAT_MUL,
    FLOAT_DIV,
    FLOAT_EQ,
    FLOAT_NEQ,
    FLOAT_LT,
    FLOAT_LE,
    FLOAT_GT,
    FLOAT_GEQ,
}

impl FloatBinOp {
    pub const fn name(self) -> &'static str {
        match self {
            Self::FLOAT_ADD => "float.add",
            Self::FLOAT_SUB => "float.sub",
            Self::FLOAT_MUL => "float.mul",
            Self::FLOAT_DIV => "float.div",
            Self::FLOAT_EQ => "float.eq",
            Self::FLOAT_NEQ => "float.neq",
            Self::FLOAT_LT => "float.lt",
            Self::FLOAT_LE => "float.le",
            Self::FLOAT_GT => "float.gt",
            Self::FLOAT_GEQ => "float.geq",
        }
    }
}

impl Display for FloatBinOp {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FLOAT_ADD => "+",
            Self::FLOAT_SUB => "-",
            Self::FLOAT_MUL => "*",
            Self::FLOAT_DIV => "/",
            Self::FLOAT_EQ => "==",
            Self::FLOAT_NEQ => "!=",
            Self::FLOAT_LT => "<",
            Self::FLOAT_LE => "<=",
            Self::FLOAT_GT => ">",
            Self::FLOAT_GEQ => ">=",
        })
    }
}

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StridedPtrOp {
    PTR_ADD,
    PTR_SUB,
    PTR_DIFF,
}

impl StridedPtrOp {
    pub const fn name(self) -> &'static str {
        match self {
            Self::PTR_ADD => "pointer.add",
            Self::PTR_SUB => "pointer.sub",
            Self::PTR_DIFF => "pointer.diff",
        }
    }
}

impl Display for StridedPtrOp {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PTR_ADD => "+",
            Self::PTR_SUB => "-",
            Self::PTR_DIFF => "diff",
        })
    }
}

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PtrCmpOp {
    PTR_EQ,
    PTR_NEQ,
    PTR_LT,
    PTR_LEQ,
    PTR_GT,
    PTR_GEQ,
}

impl PtrCmpOp {
    pub const fn name(self) -> &'static str {
        match self {
            Self::PTR_EQ => "pointer.eq",
            Self::PTR_NEQ => "pointer.neq",
            Self::PTR_LT => "pointer.lt",
            Self::PTR_LEQ => "pointer.leq",
            Self::PTR_GT => "pointer.gt",
            Self::PTR_GEQ => "pointer.geq",
        }
    }
}

impl Display for PtrCmpOp {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PTR_EQ => "==",
            Self::PTR_NEQ => "!=",
            Self::PTR_LT => "<",
            Self::PTR_LEQ => "<=",
            Self::PTR_GT => ">",
            Self::PTR_GEQ => ">=",
        })
    }
}

#[derive(Debug, Clone)]
pub enum IntIntrinsic<Val> {
    Unary {
        op: IntUnOp,
        value: Val,
    },
    Binary {
        op: IntBinOp,
        lhs: Val,
        rhs: Val,
    },
    Cast {
        value: Val,
        sign_extend: bool,
    },
    ToFloat {
        value: Val,
        signed: bool,
    },
    ToPtr {
        value: Val,
        sign_extend: bool,
    },
}

impl<Val> IntIntrinsic<Val> {
    pub fn map<U>(&self, mut f: impl FnMut(&Val) -> U) -> IntIntrinsic<U> {
        match self {
            Self::Unary { op, value } => IntIntrinsic::Unary {
                op: *op,
                value: f(value),
            },
            Self::Binary { op, lhs, rhs } => IntIntrinsic::Binary {
                op: *op,
                lhs: f(lhs),
                rhs: f(rhs),
            },
            Self::Cast { value, sign_extend } => IntIntrinsic::Cast {
                value: f(value),
                sign_extend: *sign_extend,
            },
            Self::ToFloat { value, signed } => IntIntrinsic::ToFloat {
                value: f(value),
                signed: *signed,
            },
            Self::ToPtr { value, sign_extend } => IntIntrinsic::ToPtr {
                value: f(value),
                sign_extend: *sign_extend,
            },
        }
    }

    pub fn visit_values(&self, mut f: impl FnMut(&Val)) {
        match self {
            Self::Unary { value, .. }
            | Self::Cast { value, .. }
            | Self::ToFloat { value, .. }
            | Self::ToPtr { value, .. } => f(value),
            Self::Binary { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum FloatIntrinsic<Val> {
    Unary {
        op: FloatUnOp,
        value: Val,
    },
    Binary {
        op: FloatBinOp,
        lhs: Val,
        rhs: Val,
    },
    Cast {
        value: Val,
    },
    ToInt {
        value: Val,
        signed: bool,
    },
}

impl<Val> FloatIntrinsic<Val> {
    pub fn map<U>(&self, mut f: impl FnMut(&Val) -> U) -> FloatIntrinsic<U> {
        match self {
            Self::Unary { op, value } => FloatIntrinsic::Unary {
                op: *op,
                value: f(value),
            },
            Self::Binary { op, lhs, rhs } => FloatIntrinsic::Binary {
                op: *op,
                lhs: f(lhs),
                rhs: f(rhs),
            },
            Self::Cast { value } => FloatIntrinsic::Cast { value: f(value) },
            Self::ToInt { value, signed } => FloatIntrinsic::ToInt {
                value: f(value),
                signed: *signed,
            },
        }
    }

    pub fn visit_values(&self, mut f: impl FnMut(&Val)) {
        match self {
            Self::Unary { value, .. }
            | Self::Cast { value }
            | Self::ToInt { value, .. } => f(value),
            Self::Binary { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum PtrIntrinsic<Val> {
    Strided {
        op: StridedPtrOp,
        lhs: Val,
        rhs: Val,
        stride: usize,
    },
    Compare {
        op: PtrCmpOp,
        lhs: Val,
        rhs: Val,
    },
    ToInt {
        ptr: Val,
    },
}

impl<Val> PtrIntrinsic<Val> {
    pub fn map<U>(&self, mut f: impl FnMut(&Val) -> U) -> PtrIntrinsic<U> {
        match self {
            Self::Strided {
                op,
                lhs,
                rhs,
                stride,
            } => PtrIntrinsic::Strided {
                op: *op,
                lhs: f(lhs),
                rhs: f(rhs),
                stride: *stride,
            },
            Self::Compare { op, lhs, rhs } => PtrIntrinsic::Compare {
                op: *op,
                lhs: f(lhs),
                rhs: f(rhs),
            },
            Self::ToInt { ptr } => PtrIntrinsic::ToInt { ptr: f(ptr) },
        }
    }

    pub fn visit_values(&self, mut f: impl FnMut(&Val)) {
        match self {
            Self::ToInt { ptr } => f(ptr),
            Self::Strided { lhs, rhs, .. } | Self::Compare { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
        }
    }
}

pub type MIRIntIntrinsic = IntIntrinsic<MIRValue>;
pub type MIRFloatIntrinsic = FloatIntrinsic<MIRValue>;
pub type MIRPtrIntrinsic = PtrIntrinsic<MIRValue>;

#[derive(Debug, Clone)]
pub enum MIRIntrinsic {
    Int {
        out: MIRTarget,
        op: MIRIntIntrinsic,
    },
    Float {
        out: MIRTarget,
        op: MIRFloatIntrinsic,
    },
    Pointer {
        out: MIRTarget,
        op: MIRPtrIntrinsic,
    },
    Aggregate(MIRAggregateIntrinsic),
    Internal(MIRInternalIntrinsic),
    VA(MIRVAIntrinsic),
}

#[derive(Debug, Clone)]
pub enum MIRAggregateIntrinsic {
    SumIndex {
        out: MIRTarget,
        value: MIRValue,
        sum_ty: MIRTypeID,
    },
    SumVariant {
        out: MIRTarget,
        base: MIRValue,
        variant: usize,
        sum_ty: MIRTypeID,
    },

    AggregateInit {
        out: MIRTarget,
        ty: MIRTypeID,
        fields: Vec<(usize, MIRValue)>,
    },
    StructField {
        out: MIRTarget,
        base: MIRValue,
        field: usize,
        struct_ty: MIRTypeID,
    },
}

#[derive(Debug, Clone)]
pub enum MIRInternalIntrinsic {
    AdoptPlace {
        place: MIRPlaceID,
        address: MIRValue,
    },
    PlaceAddress {
        out: MIRTarget,
        place: MIRPlaceID,
    },
    Bitcast {
        out: MIRTarget,
        value: MIRValue,
        target_ty: MIRTypeID,
    },

    Assert {
        condition: MIRValue,
        message: String,
    },
    Assume {
        condition: MIRValue,
    },
    Trap,
}

#[derive(Debug, Clone)]
pub enum MIRVAIntrinsic {
    VaStart {
        list: MIRValue,
        last: MIRValue,
    },
    VaEnd {
        list: MIRValue,
    },
    VaArg {
        out: MIRTarget,
        list: MIRValue,
        ty: MIRTypeID,
    },
}

impl From<MIRAggregateIntrinsic> for MIRIntrinsic {
    fn from(value: MIRAggregateIntrinsic) -> Self {
        MIRIntrinsic::Aggregate(value)
    }
}

impl From<MIRInternalIntrinsic> for MIRIntrinsic {
    fn from(value: MIRInternalIntrinsic) -> Self {
        MIRIntrinsic::Internal(value)
    }
}

impl From<MIRVAIntrinsic> for MIRIntrinsic {
    fn from(value: MIRVAIntrinsic) -> Self {
        MIRIntrinsic::VA(value)
    }
}

impl MIRIntrinsic {
    pub fn output_target(&self) -> Option<&MIRTarget> {
        match self {
            Self::Int { out, .. } | Self::Float { out, .. } | Self::Pointer { out, .. } => {
                Some(out)
            }
            Self::Aggregate(op) => match op {
                MIRAggregateIntrinsic::SumIndex { out, .. }
                | MIRAggregateIntrinsic::SumVariant { out, .. }
                | MIRAggregateIntrinsic::AggregateInit { out, .. }
                | MIRAggregateIntrinsic::StructField { out, .. } => Some(out),
            },
            Self::Internal(op) => match op {
                MIRInternalIntrinsic::PlaceAddress { out, .. }
                | MIRInternalIntrinsic::Bitcast { out, .. } => Some(out),
                MIRInternalIntrinsic::AdoptPlace { .. }
                | MIRInternalIntrinsic::Assert { .. }
                | MIRInternalIntrinsic::Assume { .. }
                | MIRInternalIntrinsic::Trap => None,
            },
            Self::VA(op) => match op {
                MIRVAIntrinsic::VaArg { out, .. } => Some(out),
                MIRVAIntrinsic::VaStart { .. } | MIRVAIntrinsic::VaEnd { .. } => None,
            },
        }
    }
}
