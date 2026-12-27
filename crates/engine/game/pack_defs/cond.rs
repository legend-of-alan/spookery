//! The conditions on a rule or an exit, and the comparison a condition or a `crosses:` makes.

use spookery_protocol::CollisionLayer;

use super::expr::Expr;
use super::grammar;

#[derive(Clone)]
pub enum Cond {
    HasItem {
        subject: grammar::Actor,
        id: String,
        count: Expr,
    },
    Meter {
        of: grammar::Object,
        id: String,
        op: Op,
        value: Expr,
    },
    Flag {
        of: grammar::Object,
        id: String,
        is: bool,
    },
    At {
        subject: grammar::Actor,
        area_id: String,
    },
    /// A tick of cycle `id` in `from..to`, wrapping past the cycle's end when `from > to`.
    Cycle {
        id: String,
        from: Expr,
        to: Expr,
    },
    Players {
        op: Op,
        value: Expr,
    },
    NoteExists(String),
    /// The subject has item `id` equipped.
    Equipped {
        subject: grammar::Actor,
        id: String,
    },
    /// The tile `of` stands on, or a tile target, has `tag`.
    TileTag {
        of: grammar::Actor,
        tag: String,
    },
    /// `from` and `to` are in one area and at most `max_tiles` tiles apart, a diagonal step
    /// counting as one.
    Within {
        from: grammar::Actor,
        to: grammar::Actor,
        max_tiles: Expr,
    },
    /// `from` and `to` are in one area and no tile between them blocks `layer`.
    LineClear {
        from: grammar::Actor,
        to: grammar::Actor,
        layer: CollisionLayer,
    },
    All(Vec<Cond>),
    Any(Vec<Cond>),
    Not(Box<Cond>),
}

impl Cond {
    /// Calls `visit` on every leaf condition, walking into `all`, `any` and `not`.
    pub(crate) fn visit<'a>(&'a self, mut visit: impl FnMut(&'a Cond)) {
        fn walk<'a>(cond: &'a Cond, visit: &mut impl FnMut(&'a Cond)) {
            match cond {
                Cond::All(inner) | Cond::Any(inner) => {
                    for cond in inner {
                        walk(cond, visit);
                    }
                }
                Cond::Not(inner) => walk(inner, visit),
                leaf => visit(leaf),
            }
        }
        walk(self, &mut visit);
    }

    /// Every number a leaf holds: an item count, a meter or player value, a cycle's bounds, a
    /// distance, walking into `all`, `any` and `not`.
    pub(crate) fn collect_exprs(&self) -> Vec<&Expr> {
        let mut exprs = Vec::new();
        self.visit(|cond| match cond {
            Cond::HasItem { count: value, .. }
            | Cond::Meter { value, .. }
            | Cond::Players { value, .. }
            | Cond::Within {
                max_tiles: value, ..
            } => exprs.push(value),
            Cond::Cycle { from, to, .. } => exprs.extend([from, to]),
            _ => {}
        });
        exprs
    }
}

#[derive(Clone, Copy)]
pub enum Op {
    Lt,
    Le,
    Eq,
    Ge,
    Gt,
}
