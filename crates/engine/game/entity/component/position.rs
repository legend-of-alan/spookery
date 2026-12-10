//! Where each actor is.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::game::change::Change;
use crate::game::ecs;
use crate::game::entity::component::{self, build_text_value};
use crate::game::pack_defs::entity::{self, PathId, PlaceId};
use crate::Reason;

/// An actor's position: in a place, or on a path while they walk it, in neither place. The
/// save writes a place as its id and a walk as `{path: <id>, to: <place>}`: a two-way path
/// alone cannot say which way they go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Position {
    Place(PlaceId),
    Path {
        #[serde(rename = "path")]
        path_id: PathId,
        #[serde(rename = "to")]
        to_place_id: PlaceId,
    },
}

impl ecs::Component for Position {
    type Value = Position;
    const ID: &'static str = "position";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(positions: BTreeMap<entity::Id, Self>);
}

impl<'w> ecs::Ref<'w, '_, Position> {
    pub fn get(&self) -> Option<&'w Position> {
        self.store().get(self.id)
    }

    /// The place the actor stands in, `None` while they walk.
    pub fn place_id(&self) -> Option<&'w PlaceId> {
        self.get().and_then(Position::place_id)
    }
}

impl ecs::Mut<'_, Position> {
    /// Put the actor at `to`: in a place, or on a path while they walk.
    pub fn set(&mut self, to: impl Into<Position>) -> Result<(), Reason> {
        self.check_write()?;
        let to = to.into();
        let key = self.build_change_key(None);
        let before = build_text_value(self.store().get(self.id).map(Position::to_string));
        let change = Change::new(key, before, build_text_value(Some(to.to_string())));
        let (id, (store, transaction)) = (self.id.clone(), self.store_mut());
        store.set(transaction, id, Some(to), [change.into()]);
        Ok(())
    }
}

impl Position {
    /// The place they stand in, `None` while they walk.
    pub fn place_id(&self) -> Option<&PlaceId> {
        match self {
            Position::Place(id) => Some(id),
            Position::Path { .. } => None,
        }
    }

    pub(crate) fn is_walking(&self) -> bool {
        matches!(self, Position::Path { .. })
    }

    /// They stand at `position_text`: a place id, or `path:<id>` for anyone on that path,
    /// whichever way they head. An `at` condition and a change name where someone stands this
    /// way.
    pub(crate) fn is_at(&self, position_text: &str) -> bool {
        self.to_string() == position_text
    }

    /// They stand where `other` does: in one place, or on one path whichever way each heads.
    pub(crate) fn is_with(&self, other: &Position) -> bool {
        match (self, other) {
            (Position::Place(place_id), Position::Place(other_place_id)) => {
                place_id == other_place_id
            }
            (
                Position::Path { path_id, .. },
                Position::Path {
                    path_id: other_path_id,
                    ..
                },
            ) => path_id == other_path_id,
            _ => false,
        }
    }
}

impl From<&str> for Position {
    fn from(place_id: &str) -> Self {
        Position::Place(place_id.into())
    }
}

/// A place's id, or `path:<id>` for a walker: what an `at` condition and a change name.
impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Position::Place(id) => write!(f, "{id}"),
            Position::Path { path_id, .. } => {
                write!(f, "{}", entity::Id::Path(path_id.clone()))
            }
        }
    }
}
