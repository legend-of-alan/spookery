//! The round's transaction: the keys counted toward the budget, each report for the next take,
//! the change number each store's inverses are tagged with, and the savepoints a refused action
//! rolls back to.

use std::collections::BTreeSet;

use crate::ecs::{self, Collections, World};

/// One report the round keeps, such as a store's write.
pub trait Report: Clone {
    type Key: Ord + Clone;
    /// The key it counts toward the budget, `None` when it counts none.
    fn key(&self) -> Option<&Self::Key>;
}

type Key<S> = <<S as Collections>::Report as Report>::Key;

/// What the round's writes owe it: the keys counted toward the budget, in the order they were
/// counted, each report for the next take, and the number the next inverse is tagged with. At rest
/// it has no limit and no change made.
pub(crate) struct Transaction<S: Collections> {
    /// The most keys the round may change, or `None` at rest.
    max_keys: Option<usize>,
    keys: BTreeSet<Key<S>>,
    key_order: Vec<Key<S>>,
    reports: Vec<S::Report>,
    taken_count: usize,
    /// The number the next change's inverse is tagged with: how many changes the round made.
    change_no: u64,
}

impl<S: Collections> Default for Transaction<S> {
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

impl<S: Collections> Transaction<S> {
    /// Count `key` toward the budget: `Budget` when it is new and the round's keys are spent.
    pub(super) fn count_key(&mut self, key: &Key<S>) -> Result<(), ecs::Error> {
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
    pub(super) fn report(&mut self, report: S::Report) -> Result<(), ecs::Error> {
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
/// length of each of the transaction's logs.
pub(crate) struct Savepoint<S: Collections> {
    progress: S::Progress,
    change_no: u64,
    key_count: usize,
    report_count: usize,
    taken_count: usize,
}

impl<S: Collections> World<S> {
    /// Open a round on this world that may change `max_state_keys_mutated` keys. Opening it on
    /// writes not yet accepted would forget what the round counted, so that panics in every build.
    pub(crate) fn open_round(&mut self, max_state_keys_mutated: u64) {
        let transaction = &mut self.transaction;
        assert!(
            transaction.change_no == 0,
            "a round opened on unaccepted writes"
        );
        transaction.max_keys = Some(usize::try_from(max_state_keys_mutated).unwrap_or(usize::MAX));
    }

    pub(crate) fn build_savepoint(&self) -> Savepoint<S> {
        let transaction = &self.transaction;
        Savepoint {
            progress: self.collections.read_progress(),
            change_no: transaction.change_no,
            key_count: transaction.key_order.len(),
            report_count: transaction.reports.len(),
            taken_count: transaction.taken_count,
        }
    }

    /// Undo, in every store, each change made since `point`, put the progress back, and cut the
    /// transaction back to it. The round's limit stays.
    pub(crate) fn rollback(&mut self, point: Savepoint<S>) {
        for history in self.collections.history_mut() {
            history.undo_to(point.change_no);
        }
        self.collections.set_progress(point.progress);
        let transaction = &mut self.transaction;
        transaction.change_no = point.change_no;
        for key in transaction.key_order.drain(point.key_count..) {
            transaction.keys.remove(&key);
        }
        transaction.reports.truncate(point.report_count);
        transaction.taken_count = point.taken_count;
    }

    /// Keep `report`, which no store's write made.
    pub(crate) fn report(&mut self, report: S::Report) -> Result<(), ecs::Error> {
        self.transaction.report(report)
    }

    /// Every report of the round, in the order they were made.
    pub(crate) fn reports(&self) -> &[S::Report] {
        &self.transaction.reports
    }

    /// What was reported since the last take, in the order it was made. The counted keys stay.
    pub(crate) fn take_reports(&mut self) -> Vec<S::Report> {
        let transaction = &mut self.transaction;
        let reports = transaction.reports[transaction.taken_count..].to_vec();
        transaction.taken_count = transaction.reports.len();
        reports
    }

    /// Count `key` toward the budget apart from a write: for a cost of 0, or before the write that
    /// reports it.
    pub(crate) fn count_key(&mut self, key: &Key<S>) -> Result<(), ecs::Error> {
        self.transaction.count_key(key)
    }

    /// Close the round: every store forgets its inverses, and the transaction goes back to rest.
    pub fn accept(&mut self) {
        for history in self.collections.history_mut() {
            history.clear();
        }
        self.transaction = Transaction::default();
    }
}

#[cfg(test)]
impl<S: Collections> World<S> {
    /// How many keys the round has counted toward the budget.
    pub(crate) fn read_key_count(&self) -> usize {
        self.transaction.key_order.len()
    }
}
