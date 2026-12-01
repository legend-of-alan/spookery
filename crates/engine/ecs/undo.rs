//! A store: one component's value, and the inverse of each change made to it since the last
//! accept, so a rollback puts the value back from the store alone.

use std::collections::BTreeMap;
use std::ops::Deref;

use serde::{Deserialize, Serialize};

use crate::ecs;

/// A value a store holds, and how one change to it is undone.
pub trait Undo {
    /// What one change took away: enough to put the value back, and nothing else.
    type Inverse;
    fn undo(&mut self, inverse: Self::Inverse);
}

/// A map, written one entry at a time.
pub trait Entries {
    type Key: Ord + Clone;
    type Value: PartialEq;
    fn get(&self, key: &Self::Key) -> Option<&Self::Value>;
    /// Put `value` under `key`, `None` taking the entry off. The previous value. The key
    /// is cloned only for an entry that is new.
    fn put(&mut self, key: &Self::Key, value: Option<Self::Value>) -> Option<Self::Value>;
}

/// The previous value of one entry: `None` when it was not there.
pub struct EntryInverse<K, V> {
    key: K,
    previous: Option<V>,
}

impl<T: Entries> Undo for T {
    type Inverse = EntryInverse<T::Key, T::Value>;
    fn undo(&mut self, inverse: Self::Inverse) {
        self.put(&inverse.key, inverse.previous);
    }
}

impl<K: Ord + Clone, V: PartialEq> Entries for BTreeMap<K, V> {
    type Key = K;
    type Value = V;
    fn get(&self, key: &K) -> Option<&V> {
        BTreeMap::get(self, key)
    }
    fn put(&mut self, key: &K, value: Option<V>) -> Option<V> {
        match (value, self.get_mut(key)) {
            (Some(value), Some(previous)) => Some(std::mem::replace(previous, value)),
            (Some(value), None) => self.insert(key.clone(), value),
            (None, _) => self.remove(key),
        }
    }
}

/// A store's history of inverses, as a rollback and an accept work through it.
pub trait History {
    /// A rollback: undo every change numbered `change_no` or later, newest first.
    fn undo_to(&mut self, change_no: u64);
    /// An accept: drop every inverse, so nothing rolls the value back past here.
    fn clear(&mut self);
}

/// One component's value, and beside it the inverse of each change made since the last accept,
/// oldest first, each tagged with the change number the transaction gave it. The file holds the
/// value alone.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct Store<T: Undo> {
    value: T,
    #[serde(skip)]
    history: Vec<(u64, T::Inverse)>,
}

impl<T: Undo + Default> Default for Store<T> {
    fn default() -> Self {
        Store::from(T::default())
    }
}

impl<T: Undo> From<T> for Store<T> {
    fn from(value: T) -> Self {
        Store {
            value,
            history: Vec::new(),
        }
    }
}

/// Reads; there is no `DerefMut`.
impl<T: Undo> Deref for Store<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T: Undo> Store<T> {
    /// Make one change with `change`, which hands back its inverse; push the inverse onto the
    /// history under the transaction's next change number, then count and keep each of `reports`
    /// in order. A `Budget` from a report leaves the change made, for the caller's savepoint to
    /// undo.
    pub(super) fn record<Parent: ecs::Rollback>(
        &mut self,
        transaction: &mut ecs::Transaction<Parent>,
        change: impl FnOnce(&mut T) -> T::Inverse,
        reports: impl IntoIterator<Item = Parent::Report>,
    ) -> Result<(), ecs::Error> {
        let inverse = change(&mut self.value);
        self.history.push((transaction.next_change_no(), inverse));
        (reports.into_iter()).try_for_each(|report| transaction.report(report))
    }
}

impl<T: Undo> History for Store<T> {
    fn undo_to(&mut self, change_no: u64) {
        while let Some((_, inverse)) = self.history.pop_if(|(at, _)| *at >= change_no) {
            self.value.undo(inverse);
        }
    }

    fn clear(&mut self) {
        self.history.clear();
    }
}

impl<T: Entries> Store<T> {
    /// Set `value` under `key`, `None` taking the entry off. If the entry moves, its inverse goes
    /// onto the history and `reports` are counted and kept, as `record` says; if it does not,
    /// nothing is, and `reports` are dropped unread. The one way an entry changes, and the one
    /// place its write reports.
    pub(crate) fn set<Parent: ecs::Rollback>(
        &mut self,
        transaction: &mut ecs::Transaction<Parent>,
        key: T::Key,
        value: Option<T::Value>,
        reports: impl IntoIterator<Item = Parent::Report>,
    ) -> Result<(), ecs::Error> {
        if self.value.get(&key) == value.as_ref() {
            return Ok(());
        }
        let undo = |store: &mut T| EntryInverse {
            previous: store.put(&key, value),
            key,
        };
        self.record(transaction, undo, reports)
    }
}

/// Holds a value for every entity. Production code can only set one for an entity already
/// present; adding and taking one off are for the entity lifecycle only fixtures run.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct DenseStore<Id: Ord + Clone, V: PartialEq>(Store<BTreeMap<Id, V>>);

/// Empty, whether or not `V` has a default.
impl<Id: Ord + Clone, V: PartialEq> Default for DenseStore<Id, V> {
    fn default() -> Self {
        DenseStore(Store::default())
    }
}

/// Reads; there is no `DerefMut`.
impl<Id: Ord + Clone, V: PartialEq> Deref for DenseStore<Id, V> {
    type Target = BTreeMap<Id, V>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<Id: Ord + Clone, V: PartialEq> DenseStore<Id, V> {
    /// Set `id`'s value as `Store::set` does: `UnknownId` for an entity with none.
    pub(crate) fn set<Parent: ecs::Rollback>(
        &mut self,
        transaction: &mut ecs::Transaction<Parent>,
        id: &Id,
        value: V,
        reports: impl IntoIterator<Item = Parent::Report>,
    ) -> Result<(), ecs::Error> {
        self.0.get(id).ok_or(ecs::Error::UnknownId)?;
        self.0.set(transaction, id.clone(), Some(value), reports)
    }

    /// Give `id` a value, or with `None` take it off: the entity lifecycle.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn put<Parent: ecs::Rollback>(
        &mut self,
        transaction: &mut ecs::Transaction<Parent>,
        id: &Id,
        value: Option<V>,
    ) {
        let put = self.0.set(transaction, id.clone(), value, []);
        put.expect("a write that reports nothing is never refused");
    }
}

impl<Id: Ord + Clone, V: PartialEq> History for DenseStore<Id, V> {
    fn undo_to(&mut self, change_no: u64) {
        self.0.undo_to(change_no);
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}
