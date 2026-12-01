//! What a round reports: the change keys a commit watches, with their previous values, and its
//! memory lines.

use std::fmt;

use serde::{Deserialize, Serialize};
pub(crate) use spookery_protocol::ChangeValue;

use crate::ecs;
use crate::game::component::Meter;
use crate::game::entity;
use crate::pack_defs;
use crate::pack_defs::entity::ActorId;
use crate::Reason;

/// One budget identity: the component a commit changed, the entity it is on, and the id
/// of the entry under that component, `None` when the entity has one value of it. The
/// commit diff summary is this type's `Display`, sorted as text. It is not a path inside
/// `save.yaml`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    /// The component's `ID` or, for an actor's action state, the part of it that moved.
    pub component_id: &'static str,
    pub entity_id: pack_defs::entity::Id,
    /// The id of the entry under the component, such as meter `vigor` or item `rope`.
    pub entry_id: Option<String>,
}

/// `<collection>_<component> <id> [<entry>]`, such as `actor_meter rowan vigor` or
/// `world_flag bells_rung`: the world has no id to spell.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let component = self.component_id;
        match &self.entity_id {
            pack_defs::entity::Id::Actor(id) => write!(f, "actor_{component} {id}")?,
            pack_defs::entity::Id::Place(id) => write!(f, "place_{component} {id}")?,
            pack_defs::entity::Id::Path(id) => write!(f, "path_{component} {id}")?,
            pack_defs::entity::Id::Story(id) => write!(f, "story_{component} {id}")?,
            pack_defs::entity::Id::Global => write!(f, "world_{component}")?,
        }
        match &self.entry_id {
            Some(entry_id) => write!(f, " {entry_id}"),
            None => Ok(()),
        }
    }
}

impl Key {
    /// The key of `component_id`'s `entry_id` on `entity_id`: `None` when the entity has one
    /// value of it.
    pub(crate) fn new(
        component_id: &'static str,
        entity_id: entity::IdRef<'_>,
        entry_id: Option<&str>,
    ) -> Key {
        Key {
            component_id,
            entity_id: match entity_id {
                entity::IdRef::Actor(id) => pack_defs::entity::Id::Actor(id.clone()),
                entity::IdRef::Place(id) => pack_defs::entity::Id::Place(id.clone()),
                entity::IdRef::Path(id) => pack_defs::entity::Id::Path(id.clone()),
                entity::IdRef::Story(id) => pack_defs::entity::Id::Story(id.clone()),
                entity::IdRef::Global => pack_defs::entity::Id::Global,
            },
            entry_id: entry_id.map(str::to_string),
        }
    }
}

/// A key that changed, with the value before the change and the value after it: `None` when
/// the key was absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub key: Key,
    pub before: Option<ChangeValue>,
    pub after: Option<ChangeValue>,
}

impl Change {
    pub(crate) fn new(key: Key, before: Option<ChangeValue>, after: Option<ChangeValue>) -> Change {
        Change { key, before, after }
    }
}

/// What the round reports: a store's completed change, what a meter's write replaced, so the take
/// can read the meter's change as rules read the meter, or a memory line.
#[derive(Clone, Debug)]
pub enum Report {
    Change(Change),
    /// A meter's write: the stored meter it replaced.
    Meter(Key, Option<Meter>),
    /// A modifier's write: what the actor's modifiers added to the meter before it.
    Modifiers(Key, Result<i64, Reason>),
    /// A memory line, for the round's record.
    Memory(MemoryLine),
}

impl ecs::Report for Report {
    type Key = Key;

    fn key(&self) -> Option<&Key> {
        match self {
            Self::Change(change) => Some(&change.key),
            Self::Meter(key, _) | Self::Modifiers(key, _) => Some(key),
            Self::Memory(_) => None,
        }
    }
}

impl From<Change> for Report {
    fn from(change: Change) -> Self {
        Self::Change(change)
    }
}

/// A line an actor remembers, as the round's record keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryLine {
    pub round_index: u64,
    #[serde(rename = "actor")]
    pub actor_id: ActorId,
    #[serde(rename = "intent")]
    pub intent_id: String,
    pub tags: Vec<String>,
    pub text: Option<String>,
}
