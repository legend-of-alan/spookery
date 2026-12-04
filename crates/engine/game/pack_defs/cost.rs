//! What an action or a walk costs.

use super::expr::Expr;

#[derive(Clone)]
pub struct Cost {
    pub ticks: Expr,
    pub meters: Vec<(String, Expr)>,
    pub items: Vec<(String, Expr)>,
}
