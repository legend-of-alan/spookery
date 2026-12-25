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
    /// Staging only the GM reads, empty when the pack gives none.
    pub(crate) gm_notes: String,
    /// What an actor there reads, empty when the pack gives none.
    pub description: String,
    pub(crate) scene: Scene,
}

/// The scene a client draws for a place. Only `loader::assets` and its lint read it.
pub(crate) struct Scene {
    /// The place file that names it.
    pub(crate) place_file: String,
    /// The path of the scene from the pack root. It is beside `place_file`.
    pub(crate) scene_path: String,
}
