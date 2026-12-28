//! What an action costs.

use super::expr::Expr;

#[derive(Clone)]
pub(crate) struct Cost {
    pub ticks: Expr,
    pub meters: Vec<(String, Expr)>,
    pub items: Vec<(String, Expr)>,
}
