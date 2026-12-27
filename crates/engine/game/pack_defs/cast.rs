//! What the pack says about one cast member.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::entity::AreaId;
use super::grid::Position;

pub struct Def {
    pub control_type: spookery_protocol::ControlType,
    /// Where the actor starts.
    pub area_id: AreaId,
    pub position: Position,
    pub rotation: spookery_protocol::Rotation,
    /// How many of each item it starts with.
    pub item_counts: BTreeMap<String, u32>,
    /// The flags it starts with.
    pub flag_ids: Vec<String>,
    /// The base each meter starts at, where it is not the meter's own `base`.
    pub meter_bases: BTreeMap<String, i64>,
    /// The name a player reads, the id when the pack gives none.
    pub name: String,
    /// Prose about the actor that the GM reads, empty when the pack gives none.
    pub examine_text: String,
    pub idle: Option<IdleProfile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdleProfile {
    pub eligible: bool,
}
