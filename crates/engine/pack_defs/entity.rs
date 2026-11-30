//! Any entity's id, as the journal spells it, and the id of an actor, of a place, of a story and
//! of a path.

use std::borrow::Borrow;
use std::fmt;

use serde::{Deserialize, Serialize};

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

/// Declares `$id_type`, the id of an entity in one collection: a string saved as itself, which an
/// id from another collection cannot stand in for.
macro_rules! string_id {
    ($(#[$doc:meta])* $id_type:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $id_type(String);

        impl $id_type {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $id_type {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Borrow<str> for $id_type {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl PartialEq<str> for $id_type {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl From<&str> for $id_type {
            fn from(id: &str) -> Self {
                $id_type(id.to_string())
            }
        }

        impl From<String> for $id_type {
            fn from(id: String) -> Self {
                $id_type(id)
            }
        }

        impl From<$id_type> for String {
            fn from(id: $id_type) -> Self {
                id.0
            }
        }
    };
}

string_id! {
    /// An actor's id, as the cast and the save key them.
    ActorId
}

string_id! {
    /// A place's id, as the pack's places key them.
    PlaceId
}

string_id! {
    /// A story's id, as the pack's stories key them.
    StoryId
}

string_id! {
    /// A path's id: the first place its `world/map.yaml` line names, a dot, and the word a player
    /// types there, such as `docks_shop.stairs`.
    PathId
}
