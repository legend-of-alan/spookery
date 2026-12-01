//! The paths between places, and the index of each place's exits.

use std::collections::BTreeMap;

use crate::pack_defs::cond::Cond;
use crate::pack_defs::cost::Cost;
use crate::pack_defs::entity::{PathId, PlaceId};

/// What the pack says about one path.
#[derive(Clone)]
pub struct Def {
    /// The pack's `id`, or `<first place id>.<second place id>` when it leaves it out.
    pub id: PathId,
    /// The flags it starts with.
    pub flag_ids: Vec<String>,
    /// The base each meter starts at, where it is not the meter's own `base`.
    pub meter_bases: BTreeMap<String, i64>,
    /// What a player reads for it at either end. Left out, each end reads the place it goes to.
    pub name: Option<String>,
    /// The two places the entry names, in its order.
    pub end_place_ids: [PlaceId; 2],
    /// The entry says `<->`.
    pub bidirectional: bool,
    /// `cost.ticks` is the game time the walk takes.
    pub cost: Cost,
    pub if_: Vec<Cond>,
    pub locked_text: String,
    /// The flag that shows the exit, to an actor who carries it or to everyone once the world
    /// does. An exit without one is always shown.
    pub revealed_by_flag_id: Option<String>,
}

/// The pack's paths, and the index of each place's exits and of each path's id.
pub struct Paths {
    pub(crate) path_defs: Vec<Def>,
    /// Each place's exits, as indexes into `path_defs` in file order.
    pub(crate) exit_def_indexes_by_place_id: BTreeMap<PlaceId, Vec<usize>>,
    pub(crate) def_index_by_path_id: BTreeMap<PathId, usize>,
}
