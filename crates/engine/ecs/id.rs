//! Lending an id in the borrowed form the canon's lookups take.

use crate::ecs::entity;
use crate::pack_defs::id::{ActorId, PathId, PlaceId, StoryId};

/// An id of one collection, in the borrowed form the canon's lookups take.
pub trait AsIdRef {
    fn as_id_ref(&self) -> entity::IdRef<'_>;
}

impl AsIdRef for ActorId {
    fn as_id_ref(&self) -> entity::IdRef<'_> {
        entity::IdRef::Actor(self)
    }
}

impl AsIdRef for PlaceId {
    fn as_id_ref(&self) -> entity::IdRef<'_> {
        entity::IdRef::Place(self)
    }
}

impl AsIdRef for StoryId {
    fn as_id_ref(&self) -> entity::IdRef<'_> {
        entity::IdRef::Story(self)
    }
}

impl AsIdRef for PathId {
    fn as_id_ref(&self) -> entity::IdRef<'_> {
        entity::IdRef::Path(self)
    }
}
