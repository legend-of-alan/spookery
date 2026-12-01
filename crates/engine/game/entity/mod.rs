//! The entities: each collection's stores and the components it registers, and the borrowed form
//! of an entity's id the defs' `get_*` methods take.

mod actors;
pub mod component;
pub mod globals;
mod paths;
mod places;
mod stories;

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub use actors::Actors;
pub(crate) use globals::Globals;
pub(crate) use paths::Paths;
pub(crate) use places::Places;
pub(crate) use stories::Stories;

use crate::ecs;
use crate::game::Save;
use crate::pack_defs;
use crate::pack_defs::entity::{ActorId, PathId, PlaceId, StoryId};

/// A collection of the save, whose ids the defs' `get_*` methods take. The pack defines the places,
/// the paths and the stories, so rules check their ids before a write.
pub trait Entities: ecs::Collection<Id: AsIdRef, Parent = Save> {}

impl<E: ecs::Collection<Id: AsIdRef, Parent = Save>> Entities for E {}

/// Declares that `$entities` keeps `$component` in its field `$store`: by entry id, or, given the
/// field's type, at most one per entity.
macro_rules! has {
    ($entities:ty, $component:ty, $store:ident) => {
        entity::has!(@store $entities, $component, $store: ecs::MapStore<$entities, $component>);
    };
    ($entities:ty, $component:ty, $store:ident: $type:ty) => {
        entity::has!(@store $entities, $component, $store: $type);

        impl ecs::QueryData<$entities> for &$component {
            type Item<'w> = &'w <$component as ecs::Component>::Value;

            fn list_candidate_ids<'w>(
                entities: ecs::Reader<'w, $entities>,
            ) -> Option<ecs::Ids<'w, $entities>> {
                Some(Box::new(entities.open(WORLD_ACCESS).$store.keys()))
            }

            fn fetch<'w>(
                entities: ecs::Reader<'w, $entities>,
                id: &'w <$entities as ecs::Collection>::Id,
            ) -> Option<Self::Item<'w>> {
                entities.open(WORLD_ACCESS).$store.get(id)
            }
        }
    };
    (@store $entities:ty, $component:ty, $store:ident: $type:ty) => {
        impl ecs::Has<$component> for $entities {
            type Store = $type;
            fn store(&self) -> &$type {
                &self.$store
            }
            fn store_mut(&mut self) -> &mut $type {
                &mut self.$store
            }
        }
    };
}
use has;

/// An entity by reference, for the defs' `get_*` methods: no id is cloned to ask what an entity
/// carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdRef<'a> {
    Actor(&'a ActorId),
    Place(&'a PlaceId),
    Path(&'a PathId),
    Story(&'a StoryId),
    Global,
}

/// An entity's id, lent as the `IdRef` the defs' `get_*` methods take.
pub trait AsIdRef {
    fn as_id_ref(&self) -> IdRef<'_>;
}

impl AsIdRef for ActorId {
    fn as_id_ref(&self) -> IdRef<'_> {
        IdRef::Actor(self)
    }
}

impl AsIdRef for PlaceId {
    fn as_id_ref(&self) -> IdRef<'_> {
        IdRef::Place(self)
    }
}

impl AsIdRef for StoryId {
    fn as_id_ref(&self) -> IdRef<'_> {
        IdRef::Story(self)
    }
}

impl AsIdRef for PathId {
    fn as_id_ref(&self) -> IdRef<'_> {
        IdRef::Path(self)
    }
}

impl AsIdRef for pack_defs::entity::Id {
    fn as_id_ref(&self) -> IdRef<'_> {
        self.as_ref()
    }
}

impl pack_defs::entity::Id {
    pub fn as_ref(&self) -> IdRef<'_> {
        match self {
            Self::Actor(id) => IdRef::Actor(id),
            Self::Place(id) => IdRef::Place(id),
            Self::Path(id) => IdRef::Path(id),
            Self::Story(id) => IdRef::Story(id),
            Self::Global => IdRef::Global,
        }
    }
}
