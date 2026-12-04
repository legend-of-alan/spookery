//! A store: one component's value, and the inverse of each change made to it since the last
//! accept, so a rollback puts the value back from the store alone.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;

use serde::{Deserialize, Serialize};

use crate::game::ecs;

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

impl<K: Ord + Clone> Entries for BTreeSet<K> {
    type Key = K;
    type Value = ();
    fn get(&self, key: &K) -> Option<&()> {
        self.contains(key).then_some(&())
    }
    fn put(&mut self, key: &K, value: Option<()>) -> Option<()> {
        let had_key = match value {
            Some(()) => !self.insert(key.clone()),
            None => self.remove(key),
        };
        had_key.then_some(())
    }
}

/// A key whose entry belongs to one entity: that entity's id, or the pair of it and an entry id.
pub trait EntityKey<Id> {
    fn entity_id(&self) -> &Id;
    /// The entry id within the entity's row, for a key of a pair.
    fn entry_id(&self) -> Option<&str>;
}

impl<Id> EntityKey<Id> for Id {
    fn entity_id(&self) -> &Id {
        self
    }
    fn entry_id(&self) -> Option<&str> {
        None
    }
}

impl<Id> EntityKey<Id> for (Id, String) {
    fn entity_id(&self) -> &Id {
        &self.0
    }
    fn entry_id(&self) -> Option<&str> {
        Some(&self.1)
    }
}

/// A store's history of inverses, as a rollback, an accept and a journal line work through it.
pub trait History<Id> {
    /// A rollback: undo every change numbered `change_no` or later, newest first.
    fn undo_to(&mut self, change_no: u64);
    /// An accept: drop every inverse, so nothing rolls the value back past here.
    fn clear(&mut self);
    /// The entity, and the entry id when the key has one, of each entry changed since the last
    /// accept, each once.
    fn list_changed_entries(&self) -> BTreeSet<(Id, Option<String>)>;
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

impl<Id: Ord + Clone, T: Entries> History<Id> for Store<T>
where
    T::Key: EntityKey<Id>,
{
    fn undo_to(&mut self, change_no: u64) {
        while let Some((_, inverse)) = self.history.pop_if(|(at, _)| *at >= change_no) {
            self.value.undo(inverse);
        }
    }

    fn clear(&mut self) {
        self.history.clear();
    }

    fn list_changed_entries(&self) -> BTreeSet<(Id, Option<String>)> {
        let keys = self.history.iter().map(|(_, inverse)| &inverse.key);
        keys.map(|key| (key.entity_id().clone(), key.entry_id().map(str::to_string)))
            .collect()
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
        let change = |entries: &mut T| EntryInverse {
            previous: entries.put(&key, value),
            key,
        };
        self.record(transaction, change, reports)
    }
}
