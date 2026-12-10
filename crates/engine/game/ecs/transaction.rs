//! The round's transaction: each report for the next take, the change number each store's
//! inverses are tagged with, and the savepoints a refused action rolls back to.

use crate::game::ecs;

/// What the round's writes owe it: each report for the next take, and the number the next
/// inverse is tagged with. At rest it has no change made.
pub(crate) struct Transaction<T: ecs::Rollback> {
    reports: Vec<T::Report>,
    taken_count: usize,
    /// The number the next change's inverse is tagged with: how many changes the round made.
    change_no: u64,
}

impl<T: ecs::Rollback> Default for Transaction<T> {
    fn default() -> Self {
        Transaction {
            reports: Vec::new(),
            taken_count: 0,
            change_no: 0,
        }
    }
}

impl<T: ecs::Rollback> Transaction<T> {
    /// Keep `report` for the next take.
    pub(super) fn report(&mut self, report: T::Report) {
        self.reports.push(report);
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
    report_count: usize,
    taken_count: usize,
}

impl<T: ecs::Rollback> ecs::World<T> {
    pub(crate) fn build_savepoint(&self) -> Savepoint<T> {
        let transaction = &self.transaction;
        Savepoint {
            progress: self.state.read_progress(),
            change_no: transaction.change_no,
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
    /// Open a round on this world. A journal line's rows come from every inverse since the last
    /// accept, so opening a round on writes not yet accepted would put them in the round's line,
    /// and that panics in every build.
    pub(crate) fn open_round(&mut self) {
        assert!(
            self.world.transaction.change_no == 0,
            "a round opened on unaccepted writes"
        );
    }

    /// Undo, in every store, each change made since `savepoint`, put the progress back, and cut the
    /// transaction back to it. `savepoint` must be built on this world, inside this round, before
    /// `accept`.
    pub(crate) fn rollback(&mut self, savepoint: Savepoint<T>) {
        for (_, history) in self.world.state.history_mut() {
            history.undo_to(savepoint.change_no);
        }
        self.world.state.set_progress(savepoint.progress);
        let transaction = &mut self.world.transaction;
        transaction.change_no = savepoint.change_no;
        transaction.reports.truncate(savepoint.report_count);
        transaction.taken_count = savepoint.taken_count;
    }

    /// Keep `report`, which no store's write made.
    pub(crate) fn report(&mut self, report: T::Report) {
        self.world.transaction.report(report);
    }

    /// What was reported since the last take, in the order it was made.
    pub(crate) fn take_reports(&mut self) -> Vec<T::Report> {
        let transaction = &mut self.world.transaction;
        let reports = transaction.reports[transaction.taken_count..].to_vec();
        transaction.taken_count = transaction.reports.len();
        reports
    }

    /// Close the round: every store forgets its inverses, and the transaction goes back to rest.
    pub fn accept(&mut self) {
        for (_, history) in self.world.state.history_mut() {
            history.clear();
        }
        self.world.transaction = Transaction::default();
    }
}
