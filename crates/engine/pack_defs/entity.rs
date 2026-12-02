//! Any entity's id, as the journal spells it, and the id of an actor, of a place, of a story and
//! of a path.

use std::borrow::Borrow;
use std::fmt;

use serde::{Deserialize, Serialize};

/// The entity a component is on, as the journal writes it: `world`,
/// `{actor: id}`, `{place: id}`, `{path: id}` or `{story: id}`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Id {
    Actor(ActorId),
    Place(PlaceId),
    Path(PathId),
    Story(StoryId),
    World,
}

/// The end of a refused save key's error, which `diagnose_yaml` knows it by.
pub(crate) const NOT_AN_ID_MESSAGE: &str = "is not an entity id";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Actor,
    Place,
    Path,
    Story,
    World,
}

impl Id {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Actor(_) => Kind::Actor,
            Self::Place(_) => Kind::Place,
            Self::Path(_) => Kind::Path,
            Self::Story(_) => Kind::Story,
            Self::World => Kind::World,
        }
    }

    /// The id `Display` spells as `text`, `None` when it spells none.
    pub fn parse(text: &str) -> Option<Id> {
        let (prefix, id) = text.split_once(':').unwrap_or(("", text));
        match (prefix, id) {
            (_, "") => None,
            ("place", id) => Some(Self::Place(id.into())),
            ("path", id) => Some(Self::Path(id.into())),
            ("story", id) => Some(Self::Story(id.into())),
            ("", "world") => Some(Self::World),
            _ => Some(Self::Actor(text.into())),
        }
    }
}

/// The entity as a rule's `of` names it: an actor id, `place:<id>`, `path:<id>`, `story:<id>`
/// or `world`.
impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Actor(id) => write!(f, "{id}"),
            Self::Place(id) => write!(f, "place:{id}"),
            Self::Path(id) => write!(f, "path:{id}"),
            Self::Story(id) => write!(f, "story:{id}"),
            Self::World => write!(f, "world"),
        }
    }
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
