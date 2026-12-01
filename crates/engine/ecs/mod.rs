//! The ECS: a `World` owns the components of a game's entities, one store per component, and the
//! round's transaction their writes go through. It knows nothing of the game.

mod component;
pub(crate) mod nested_map;
mod query;
mod rollback;
mod transaction;
pub(crate) mod undo;

use std::ops::Deref;
use std::sync::Arc;

pub(crate) use component::{Component, EntityId, EntityStore, Map, Mut, Ref};
pub use query::{Query, QueryData, QueryFilter, With, Without};
pub(crate) use rollback::Rollback;
#[cfg(test)]
pub(crate) use transaction::Savepoint;
pub(crate) use transaction::{Report, Transaction};

/// Why a write was refused: the entity or the entry is not there to write, or the round's keys
/// are spent.
#[derive(Debug)]
pub enum Error {
    UnknownId,
    Budget,
}

/// The ECS world, which owns every component, like Bevy's `World`: the live state `T`, and the
/// round's transaction.
pub struct World<T: Rollback> {
    state: T,
    transaction: Transaction<T>,
    /// Shared with each savepoint of this world, so a rollback can refuse another world's.
    identity: Arc<()>,
}

impl<T: Rollback> Deref for World<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.state
    }
}

impl<T: Rollback> World<T> {
    /// The ECS world of `state`.
    pub fn new(state: T) -> Self {
        World {
            state,
            transaction: Transaction::default(),
            identity: Arc::default(),
        }
    }

    /// The state, given back when the world is done with it.
    pub(crate) fn into_inner(self) -> T {
        self.state
    }
}

/// A world's components, borrowed to read. It is `Copy`, and reads through `get`, `query` and its
/// own methods.
pub struct Reader<'w, T: Rollback> {
    state: &'w T,
    access: T::WorldAccess,
}

impl<T: Rollback> Clone for Reader<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Rollback> Copy for Reader<'_, T> {}

impl<'w, T: Rollback> Reader<'w, T> {
    pub(crate) fn new(state: &'w T, access: T::WorldAccess) -> Self {
        Reader { state, access }
    }

    /// `id`'s component `C`, borrowed. An entity of a kind that cannot have `C` has none.
    pub fn get<'id, C: Component<State = T>>(self, id: &'id T::EntityId) -> Ref<'w, 'id, C> {
        Ref::new(self, id)
    }

    /// What `D` reads from each entity that holds it: Bevy's `World::query`.
    pub fn query<D: QueryData<T>>(self) -> Query<'w, T, D> {
        self.query_filtered()
    }

    /// What `D` reads from each entity that holds it and passes `F`: Bevy's
    /// `World::query_filtered`.
    pub fn query_filtered<D: QueryData<T>, F: QueryFilter<T>>(self) -> Query<'w, T, D, F> {
        let data_and_filter = std::marker::PhantomData;
        Query {
            reader: self,
            data_and_filter,
        }
    }
}

/// A world borrowed to write, the only way to write its components. It reads as the world does,
/// and cannot replace the world or take its state out.
pub struct Writer<'w, T: Rollback> {
    world: &'w mut World<T>,
}

impl<T: Rollback> Deref for Writer<'_, T> {
    type Target = World<T>;
    fn deref(&self) -> &World<T> {
        self.world
    }
}

impl<'w, T: Rollback> Writer<'w, T> {
    pub(crate) fn new(world: &'w mut World<T>, _: T::WorldAccess) -> Self {
        Writer { world }
    }

    /// The state to write, and the transaction its writes go through.
    pub(crate) fn open_mut(&mut self, _: T::WorldAccess) -> (&mut T, &mut Transaction<T>) {
        (&mut self.world.state, &mut self.world.transaction)
    }

    pub(crate) fn reborrow(&mut self) -> Writer<'_, T> {
        Writer { world: self.world }
    }

    /// `id`'s component `C`, to write.
    pub fn get_mut<'a, C: Component<State = T>>(&'a mut self, id: &'a T::EntityId) -> Mut<'a, C> {
        Mut::new(self.reborrow(), id)
    }
}
