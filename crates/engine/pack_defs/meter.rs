//! One meter: its bounds, and the entity it is on.

use crate::pack_defs::entity;

#[derive(Debug)]
pub struct Def {
    /// The base it starts at, where the entity's `meter_bases` names no other.
    pub base: i64,
    /// What a player reads for the meter, or empty when the pack gives none.
    pub name: String,
    pub min: i64,
    pub base_cap: i64,
    pub max: i64,
    /// Kept off the players' views.
    pub hidden: bool,
    /// The entity the meter is on, from the file that declares it. `None` is every actor.
    pub entity_id: Option<entity::Id>,
}
