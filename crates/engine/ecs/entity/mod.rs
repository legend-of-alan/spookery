//! The entities: each collection's stores and the components it registers, how rules spell any
//! entity's id, and the borrowed form the defs' lookups take.

mod actors;
pub mod component;
pub mod globals;
mod paths;
mod places;
pub(in crate::ecs) mod query;
mod stories;

use std::fmt::{self, Debug};

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub use actors::Actors;
pub(crate) use globals::Globals;
pub(crate) use paths::Paths;
pub(crate) use places::Places;
pub use query::{Query, QueryData, QueryFilter, With, Without};
pub(crate) use stories::Stories;

use crate::ecs::Save;
use crate::pack_defs;
use crate::pack_defs::entity::{ActorId, PathId, PlaceId, StoryId};
use crate::pack_defs::PackDefs;

/// A collection of entities: the actors, the places, the paths, the stories, or the one world.
/// Its id type is its own, so an id of another collection does not compile.
pub trait Collection {
    type Id: Ord + Clone + Debug + AsIdRef;

    /// Whether `id` is one of this collection's entities. The save lists the actors; the pack's
    /// `defs` define the places, the paths and the stories; the world always is.
    fn contains(&self, defs: &PackDefs, id: &Self::Id) -> bool;

    /// Every one of this collection's entities, in id order, as `contains` lists them.
    fn list_ids<'a>(&'a self, defs: &'a PackDefs) -> query::Ids<'a, Self>;
}

/// How a collection keeps each component's store. Its module is private, so only the
/// collections, queries and component views under `entity` can name `Has`; code anywhere else
/// reads and writes through `Reader::get` and `Writer::get_mut`.
mod storage {
    use crate::ecs::component::{Component, Map};
    use crate::ecs::{entity::Collection, undo};

    /// A collection that keeps component `C` in its store `Store`.
    pub trait Has<C: Component>: Collection {
        type Store;
        fn store(&self) -> &Self::Store;
        fn store_mut(&mut self) -> &mut Self::Store;
    }

    /// The store of a component an entity holds many of, one under each entry id.
    pub(super) type MapStore<E, C> = undo::Store<Map<<E as Collection>::Id, C>>;
}
use storage::{Has, MapStore};

/// Declares that `$entities` keeps `$component` in its field `$store`: by entry id, or, given the
/// field's type, at most one per entity.
macro_rules! has {
    ($entities:ty, $component:ty, $store:ident) => {
        entity::has!(@store $entities, $component, $store: entity::MapStore<$entities, $component>);
    };
    ($entities:ty, $component:ty, $store:ident: $type:ty) => {
        entity::has!(@store $entities, $component, $store: $type);

        impl entity::QueryData<$entities> for &$component {
            type Item<'a> = &'a <$component as component::Component>::Value;

            fn list_candidate_ids<'a>(entities: Reader<'a, $entities>) -> Option<entity::query::Ids<'a, $entities>> {
                Some(Box::new(entities.components.$store.keys()))
            }

            fn fetch<'a>(
                entities: Reader<'a, $entities>,
                id: &'a <$entities as entity::Collection>::Id,
            ) -> Option<Self::Item<'a>> {
                entities.components.$store.get(id)
            }
        }
    };
    (@store $entities:ty, $component:ty, $store:ident: $type:ty) => {
        impl entity::Has<$component> for $entities {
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

/// `$body`, with `$typed` the id in the collection `$id` names and `$entities` that collection,
/// the field of the save `$save` (`&save` or `&mut save`). The one place an `entity::Id` picks
/// its collection, except a meter's value, whose actor arm adds modifiers.
macro_rules! in_collection {
    ($id:expr, [$($save:tt)+], |$entities:ident, $typed:ident| $body:expr) => {
        match $id {
            $crate::pack_defs::entity::Id::Actor($typed) => { let $entities = $($save)+.actors; $body },
            $crate::pack_defs::entity::Id::Place($typed) => { let $entities = $($save)+.places; $body },
            $crate::pack_defs::entity::Id::Path($typed) => { let $entities = $($save)+.paths; $body },
            $crate::pack_defs::entity::Id::Story($typed) => { let $entities = $($save)+.stories; $body },
            $crate::pack_defs::entity::Id::Global => {
                let ($entities, $typed) = ($($save)+.globals, &$crate::ecs::entity::globals::Id);
                $body
            }
        }
    };
}
pub(in crate::ecs) use in_collection;

/// The save, as the collection of every entity: the `entity::Id` picks the collection. Only a
/// component every collection holds has reads and writes on it, so an item does not compile.
impl Collection for Save {
    type Id = pack_defs::entity::Id;

    fn contains(&self, defs: &PackDefs, id: &Self::Id) -> bool {
        in_collection!(id, [&self], |entities, id| entities.contains(defs, id))
    }

    /// None: an `entity::Id` is built from a collection's id, not stored, so no query walks it.
    fn list_ids<'a>(&'a self, _: &'a PackDefs) -> query::Ids<'a, Self> {
        Box::new(std::iter::empty())
    }
}

/// The entity as a rule's `of` names it: an actor id, `place:<id>`, `path:<id>`, `story:<id>`
/// or `world`.
impl fmt::Display for pack_defs::entity::Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Actor(id) => write!(f, "{id}"),
            Self::Place(id) => write!(f, "place:{id}"),
            Self::Path(id) => write!(f, "path:{id}"),
            Self::Story(id) => write!(f, "story:{id}"),
            Self::Global => write!(f, "world"),
        }
    }
}

/// An entity by reference, for the defs' lookups: no id is cloned to ask what an entity
/// carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdRef<'a> {
    Actor(&'a ActorId),
    Place(&'a PlaceId),
    Path(&'a PathId),
    Story(&'a StoryId),
    Global,
}

/// An entity's id, lent as the `IdRef` the defs' lookups take.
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
