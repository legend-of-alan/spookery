//! A number in a rule: its syntax tree, and the file location it was read from.

use crate::pack_defs::grammar;

/// A number in a rule. Parsed once, when the pack loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Num(i64),
    Dice {
        count: u32,
        sides: u32,
        keep: Option<Keep>,
    },
    Meter {
        of: grammar::Object,
        id: String,
        file_location: Option<FileLocation>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Neg(Box<Expr>),
    Call {
        func: Func,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// A rule's `let:` id, a variable: its value, or with `keep`, the highest or lowest face of
    /// its one dice group.
    Let {
        id: String,
        keep: Option<Keep>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    High,
    Low,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    Min,
    Max,
}

/// A line and column in a file. Both are 1-based.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileLocation {
    pub line: u32,
    pub column: u32,
}
