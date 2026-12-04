//! The round's transaction: the keys counted toward the budget, each report for the next take,
//! the change number each store's inverses are tagged with, and the savepoints a refused action
//! rolls back to.

use std::collections::BTreeSet;

use crate::game::ecs;

/// One report the round keeps, such as a store's write.
pub trait Report: Clone {
    type Key: Ord + Clone;
    /// The key it counts toward the budget, `None` when it counts none.
    fn key(&self) -> Option<&Self::Key>;
}

type Key<T> = <<T as ecs::Rollback>::Report as Report>::Key;

/// What the round's writes owe it: the keys counted toward the budget, in the order they were
/// counted, each report for the next take, and the number the next inverse is tagged with. At rest
/// it has no limit and no change made.
pub(crate) struct Transaction<T: ecs::Rollback> {
    /// The most keys the round may change, or `None` at rest.
    max_keys: Option<usize>,
    keys: BTreeSet<Key<T>>,
    key_order: Vec<Key<T>>,
    reports: Vec<T::Report>,
    taken_count: usize,
    /// The number the next change's inverse is tagged with: how many changes the round made.
    change_no: u64,
}

impl<T: ecs::Rollback> Default for Transaction<T> {
    fn default() -> Self {
        Transaction {
            max_keys: None,
            keys: BTreeSet::new(),
            key_order: Vec::new(),
            reports: Vec::new(),
            taken_count: 0,
            change_no: 0,
        }
    }
}

impl<T: ecs::Rollback> Transaction<T> {
    /// Count `key` toward the budget: `Budget` when it is new and the round's keys are spent.
    pub(super) fn count_key(&mut self, key: &Key<T>) -> Result<(), ecs::Error> {
        if self.keys.contains(key) {
            return Ok(());
        }
        if (self.max_keys).is_some_and(|max_keys| self.keys.len() >= max_keys) {
            return Err(ecs::Error::Budget);
        }
        self.keys.insert(key.clone());
        self.key_order.push(key.clone());
        Ok(())
    }

    /// Count `report`'s key, then keep it for the next take. The write it reports has already
    /// landed, so a `Budget` here is for the caller's savepoint to undo.
    pub(super) fn report(&mut self, report: T::Report) -> Result<(), ecs::Error> {
        report.key().map_or(Ok(()), |key| self.count_key(key))?;
        self.reports.push(report);
        Ok(())
    }

    /// The number to tag the next change's inverse with.
    pub(super) fn next_change_no(&mut self) -> u64 {
        self.change_no += 1;
        self.change_no - 1
    }
}

/// How far the round had come: the world's progress, the number the next change takes, and the
/// length of each of the transaction's logs. Build it and roll back to it on the
/// same world, inside one round, before `accept`. Nothing checks this. If one ever has to outlive
/// a function, make `accept` consume or invalidate open savepoints instead of comparing worlds.
pub(crate) struct Savepoint<T: ecs::Rollback> {
    progress: T::Progress,
    change_no: u64,
    key_count: usize,
    report_count: usize,
    taken_count: usize,
}

impl<T: ecs::Rollback> ecs::World<T> {
    pub(crate) fn build_savepoint(&self) -> Savepoint<T> {
        let transaction = &self.transaction;
        Savepoint {
            progress: self.state.read_progress(),
            change_no: transaction.change_no,
            key_count: transaction.key_order.len(),
            report_count: transaction.reports.len(),
            taken_count: transaction.taken_count,
        }
    }

    /// Every report of the round, in the order they were made.
    pub(crate) fn reports(&self) -> &[T::Report] {
        &self.transaction.reports
    }
}

impl<T: ecs::Rollback> ecs::Writer<'_, T> {
    /// Open a round on this world that may change `max_state_keys_mutated` keys. Opening it on
    /// writes not yet accepted would forget what the round counted, so that panics in every build.
    pub(crate) fn open_round(&mut self, max_state_keys_mutated: u64) {
        let transaction = &mut self.world.transaction;
        assert!(
            transaction.change_no == 0,
            "a round opened on unaccepted writes"
        );
        transaction.max_keys = Some(usize::try_from(max_state_keys_mutated).unwrap_or(usize::MAX));
    }

    /// Undo, in every store, each change made since `savepoint`, put the progress back, and cut the
    /// transaction back to it. The round's limit stays. `savepoint` must be built on
    /// this world, inside this round, before `accept`.
    pub(crate) fn rollback(&mut self, savepoint: Savepoint<T>) {
        for (_, history) in self.world.state.history_mut() {
            history.undo_to(savepoint.change_no);
        }
        self.world.state.set_progress(savepoint.progress);
        let transaction = &mut self.world.transaction;
        transaction.change_no = savepoint.change_no;
        for key in transaction.key_order.drain(savepoint.key_count..) {
            transaction.keys.remove(&key);
        }
        transaction.reports.truncate(savepoint.report_count);
        transaction.taken_count = savepoint.taken_count;
    }

    /// Keep `report`, which no store's write made.
    pub(crate) fn report(&mut self, report: T::Report) -> Result<(), ecs::Error> {
        self.world.transaction.report(report)
    }

    /// What was reported since the last take, in the order it was made. The counted keys stay.
    pub(crate) fn take_reports(&mut self) -> Vec<T::Report> {
        let transaction = &mut self.world.transaction;
        let reports = transaction.reports[transaction.taken_count..].to_vec();
        transaction.taken_count = transaction.reports.len();
        reports
    }

    /// Count `key` toward the budget apart from a write: for a cost of 0, or before the write that
    /// reports it.
    pub(crate) fn count_key(&mut self, key: &Key<T>) -> Result<(), ecs::Error> {
        self.world.transaction.count_key(key)
    }

    /// Close the round: every store forgets its inverses, and the transaction goes back to rest.
    pub fn accept(&mut self) {
        for (_, history) in self.world.state.history_mut() {
            history.clear();
        }
        self.world.transaction = Transaction::default();
    }
}

#[cfg(test)]
impl<T: ecs::Rollback> ecs::World<T> {
    /// How many keys the round has counted toward the budget.
    pub(crate) fn read_key_count(&self) -> usize {
        self.transaction.key_order.len()
    }
}
