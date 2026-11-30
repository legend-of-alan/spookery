//! The ECS: a `World` owns the components of a game's entities, one store per component, and the
//! round's transaction their writes go through. It knows nothing of the game.

mod collection;
mod component;
pub(crate) mod nested_map;
mod query;
mod transaction;
pub(crate) mod undo;

use std::ops::{Deref, DerefMut};

pub(crate) use collection::{Collection, Contents, Has, MapStore};
pub(crate) use component::{Component, Map, Mut, Ref};
pub(crate) use query::Ids;
pub use query::{Query, QueryData, QueryFilter, With, Without};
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

/// The ECS world, which owns every component, like Bevy's `World`: the contents `T`, and
/// the round's transaction.
pub struct World<T: Contents> {
    contents: T,
    transaction: Transaction<T>,
}

impl<T: Contents> Deref for World<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.contents
    }
}

impl<T: Contents> DerefMut for World<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.contents
    }
}

impl<T: Contents> World<T> {
    /// The ECS world of `contents`.
    pub fn new(contents: T) -> Self {
        World {
            contents,
            transaction: Transaction::default(),
        }
    }

    /// The contents, given back when the world is done with them.
    pub(crate) fn into_inner(self) -> T {
        self.contents
    }

    /// The contents, and the transaction their writes go through.
    pub(crate) fn open_mut(&mut self, _: T::WorldAccess) -> (&mut T, &mut Transaction<T>) {
        (&mut self.contents, &mut self.transaction)
    }
}

/// One collection, borrowed to read. It is `Copy`, and reads through `get`, `query` and its own
/// methods.
pub struct Reader<'w, E> {
    components: &'w E,
}

impl<E> Clone for Reader<'_, E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<E> Copy for Reader<'_, E> {}

impl<'w, E: Collection> Reader<'w, E> {
    pub(crate) fn new(components: &'w E, _: <E::Parent as Contents>::WorldAccess) -> Self {
        Reader { components }
    }

    /// The collection itself, with its stores.
    pub(crate) fn open(self, _: <E::Parent as Contents>::WorldAccess) -> &'w E {
        self.components
    }

    /// `id`'s component `C`, borrowed. A collection that does not hold `C` has no reads on it.
    pub fn get<C: Component>(self, id: &'w E::Id) -> Ref<'w, E, C> {
        Ref::new(self, id)
    }

    /// What `D` reads from each entity that holds it: Bevy's `World::query`.
    pub fn query<D: QueryData<E>>(self) -> Query<'w, E, D> {
        self.query_filtered()
    }

    /// What `D` reads from each entity that holds it and passes `F`: Bevy's
    /// `World::query_filtered`.
    pub fn query_filtered<D: QueryData<E>, F: QueryFilter<E>>(self) -> Query<'w, E, D, F> {
        let data_and_filter = std::marker::PhantomData;
        Query {
            entities: self,
            data_and_filter,
        }
    }
}

/// One collection's components, with the round's transaction, borrowed apart from the rest of the
/// world: the only way to write them. It reads and writes only through `get_mut` and its own
/// methods.
pub struct Writer<'w, E: Collection> {
    components: &'w mut E,
    transaction: &'w mut Transaction<E::Parent>,
}

impl<'w, E: Collection> Writer<'w, E> {
    pub(crate) fn new(
        components: &'w mut E,
        transaction: &'w mut Transaction<E::Parent>,
        _: <E::Parent as Contents>::WorldAccess,
    ) -> Self {
        Writer {
            components,
            transaction,
        }
    }

    /// The collection itself, with its stores, and the transaction their writes go through.
    pub(crate) fn open_mut(
        &mut self,
        _: <E::Parent as Contents>::WorldAccess,
    ) -> (&mut E, &mut Transaction<E::Parent>) {
        (self.components, self.transaction)
    }

    /// The same collection, to read.
    pub(crate) fn reader(&self) -> Reader<'_, E> {
        Reader {
            components: self.components,
        }
    }

    /// `id`'s component `C`, to write. A collection that does not hold `C` has no writes on it.
    pub fn get_mut<'a, C: Component>(&'a mut self, id: &'a E::Id) -> Mut<'a, E, C> {
        let writer = Writer {
            components: &mut *self.components,
            transaction: &mut *self.transaction,
        };
        Mut::new(writer, id)
    }
}
