//! What the pack says about the world itself.

use std::collections::BTreeMap;

use crate::pack_defs::entity::{ActorId, PlaceId};

#[derive(Default)]
pub struct Def {
    /// The flags it starts with.
    pub flag_ids: Vec<String>,
    /// Each meter's starting base, where it is not the meter's own `base`.
    pub meter_bases: BTreeMap<String, i64>,
    /// The notes the world starts with, by id.
    pub notes: BTreeMap<String, Note>,
}

/// A note the world starts with.
pub struct Note {
    pub to_ids: Vec<ActorId>,
    pub place_id: Option<PlaceId>,
    pub text: String,
}
