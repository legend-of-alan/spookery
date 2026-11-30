//! Any entity's id, as the journal spells it.

use serde::{Deserialize, Serialize};

use crate::pack_defs::id::{ActorId, PathId, PlaceId, StoryId};

/// The entity a meter, a flag or an item count is on, as the journal writes it: `world`,
/// `{actor: id}`, `{place: id}`, `{path: id}` or `{story: id}`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Id {
    Actor(ActorId),
    Place(PlaceId),
    Path(PathId),
    Story(StoryId),
    #[serde(rename = "world")]
    Global,
}
