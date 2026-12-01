//! What a `World` needs from its live state, the collections in it, and how each keeps its stores.

use crate::ecs::{self, undo};

/// What a `World` needs from its live state to run a round and undo it: the report type, the
/// `WorldAccess` key, the progress, and the undo histories.
pub trait Rollback {
    /// What the round's writes report.
    type Report: ecs::Report;
    /// Opens a `Reader`, a `Writer` or the state to write. Only code that can build one reaches
    /// them.
    type WorldAccess;
    /// How far the state has come: the values no store holds that `World::rollback`
    /// puts back.
    type Progress;
    fn read_progress(&self) -> Self::Progress;
    fn set_progress(&mut self, progress: Self::Progress);
    /// Every collection's stores, as the histories `World::rollback` undoes and
    /// `World::accept` clears.
    fn history_mut(&mut self) -> impl Iterator<Item = &mut dyn undo::History>;
}

/// A collection of entities. Its id type is its own, so an id of another collection does not
/// compile.
pub trait Collection {
    type Id: Ord + Clone;
    type Parent: Rollback;

    /// Whether a write may put a component on `id`.
    fn allows_write(&self, _: &Self::Id) -> bool {
        true
    }

    /// Every entity the collection lists, in id order: none when it cannot list them.
    fn list_ids(&self) -> ecs::Ids<'_, Self> {
        Box::new(std::iter::empty())
    }
}

/// A collection that keeps component `C` in its store `Store`.
pub trait Has<C: ecs::Component>: Collection {
    type Store;
    fn store(&self) -> &Self::Store;
    fn store_mut(&mut self) -> &mut Self::Store;
}

/// The store of a component an entity holds many of, one under each entry id.
pub(crate) type MapStore<E, C> = undo::Store<ecs::Map<<E as Collection>::Id, C>>;
