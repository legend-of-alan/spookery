//! The words a pack line names its actor, its entity and its receiver with: `subject:`, `of:` and
//! `to:`.

use crate::pack_defs::id::{ActorId, PathId, PlaceId, StoryId};

/// The actor an arrive or leave watch names with `subject:`. Omitted, it is `any`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Subject {
    Any,
    Pc,
    Npc,
    Id(String),
}

/// The actor a slot that needs one names: `subject:`, `to:` on a modifier or a memory, and a
/// nested attempt's `by:`, the actor told that attempt's outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Actor {
    Self_,
    Target,
    Id(ActorId),
}

/// A grammatical object a pack line names, including but not limited to a direct object, an
/// indirect object or the object of a preposition. The pack writes `world` for
/// `Object::Global`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Object {
    Actor(Actor),
    Here,
    Global,
    Place(PlaceId),
    /// A path, `path:<id>`, whose one flag is `open`.
    Path(PathId),
    Story(StoryId),
}
