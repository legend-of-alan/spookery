//! What the pack says about one place.

use std::collections::BTreeMap;

pub struct Def {
    /// How many of each item it starts with.
    pub item_counts: BTreeMap<String, u32>,
    /// The flags it starts with.
    pub flag_ids: Vec<String>,
    /// The base each meter starts at, where it is not the meter's own `base`.
    pub meter_bases: BTreeMap<String, i64>,
    /// The name a player reads, the id when the pack gives none.
    pub name: String,
    pub body: String,
}
