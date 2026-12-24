//! What the pack defines, as plain data, and the ids it names.

pub(crate) mod cast;
pub(crate) mod cond;
pub(crate) mod cost;
pub(crate) mod entity;
pub(crate) mod expr;
pub(crate) mod grammar;
pub(crate) mod item;
pub(crate) mod meter;
pub(crate) mod modifier;
pub(crate) mod path;
pub(crate) mod place;
pub(crate) mod rule;
pub(crate) mod start;
pub(crate) mod story;
pub(crate) mod world;

use std::collections::BTreeMap;

use entity::{ActorId, PlaceId, StoryId};

/// Everything the pack defines. Loading builds it, nothing changes it, and one `Arc` shares it.
pub struct PackDefs {
    pub world: world::Def,
    pub places: BTreeMap<PlaceId, place::Def>,
    /// Every entry under `paths:` in `world/map.yaml`, in file order, and the index of each
    /// place's exits.
    pub paths: path::Paths,
    pub cast: BTreeMap<ActorId, cast::Def>,
    pub(crate) stories: BTreeMap<StoryId, story::Def>,
    pub rules: rule::Rules,
    /// The meters `rules/meters.yaml` gives every actor, and those one cast, place or story
    /// file gives its entity. An id is listed once.
    pub meters: BTreeMap<String, meter::Def>,
    /// The meters `world/meters.yaml` gives the world. An id here may also be an actor meter.
    pub(crate) world_meters: BTreeMap<String, meter::Def>,
    /// The modifiers `rules/modifiers.yaml` defines. Each one modifies an actor meter.
    pub modifiers: BTreeMap<String, modifier::Def>,
    pub items: BTreeMap<String, item::Def>,
    /// The slots gear is equipped in, in the order `world/slots.yaml` lists them: the order their
    /// gear's rules are tried in, and the order a client draws that gear in.
    pub slot_ids: Vec<String>,
    /// Rounds between journal checkpoints. `save.yaml` is rewritten then.
    pub(crate) checkpoint_every: u64,
    /// Rounds one journal line holds. A session also commits its line when it closes.
    pub(crate) commit_every: u64,
    /// `gm_brief` in `pack.yaml`: the tone, narrative style and story goal for the GM, empty when
    /// the pack has none.
    pub(crate) gm_brief: String,
}
