//! What the pack says about one story.

use std::collections::BTreeMap;

pub(crate) struct Def {
    /// The flags it starts with.
    pub flag_ids: Vec<String>,
    /// The base each meter starts at, where it is not the meter's own `base`.
    pub meter_bases: BTreeMap<String, i64>,
    /// The name a player reads, the id when the pack gives none.
    pub name: String,
}
