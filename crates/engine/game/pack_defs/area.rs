//! What the pack says about one area.

use std::collections::BTreeMap;

use super::exit;
use super::grid::{FloorItemCounts, Grid, Position};

pub struct Def {
    pub grid: Grid,
    /// Where an actor teleported in lands when the effect names no position. Left out, it is the
    /// first open tile.
    pub entry_position: Option<Position>,
    /// The ways out, in file order.
    pub exits: Vec<exit::Def>,
    /// How many of each item it starts with, by the tile they lie on.
    pub floor_item_counts: FloorItemCounts,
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
    /// The area file, for a diagnostic to name.
    pub(crate) file: String,
    /// The path of the mesh a client draws, from the pack root. It is beside `file`.
    pub(crate) mesh_path: String,
}

impl Def {
    /// The exit with `id`, if the area has one.
    pub(crate) fn find_exit(&self, id: &str) -> Option<&exit::Def> {
        self.exits.iter().find(|exit| exit.id == id)
    }
}
