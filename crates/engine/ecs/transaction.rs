//! The round's transaction: the keys counted toward the budget, each report for the next take,
//! the memory lines, the change number each store's inverses are tagged with, and the savepoints
//! a refused action rolls back to.

use std::collections::BTreeSet;

use super::{change, undo, MemoryLine};
use crate::ecs;
use crate::Reason;

/// What the round's writes owe it: the keys counted toward the budget, in the order they were
/// counted, each report for the next take, the memory lines, and the number the next inverse is
/// tagged with. At rest it has no limits and no change made.
#[derive(Default)]
pub(crate) struct Transaction {
    /// The round's limits, or `None` at rest.
    limits: Option<Limits>,
    keys: BTreeSet<change::Key>,
    key_order: Vec<change::Key>,
    reports: Vec<change::Report>,
    taken_count: usize,
    memories: Vec<MemoryLine>,
    memory_writes: u64,
    /// The number the next change's inverse is tagged with: how many changes the round made.
    change_no: u64,
}

#[derive(Clone, Copy)]
struct Limits {
    keys: usize,
    memory_writes: u64,
}

impl Transaction {
    /// Count `key` toward the budget: `BUDGET` when it is new and the round's keys are spent.
    pub(super) fn count_key(&mut self, key: &change::Key) -> Result<(), Reason> {
        if self.keys.contains(key) {
            return Ok(());
        }
        if self
            .limits
            .is_some_and(|limits| self.keys.len() >= limits.keys)
        {
            return Err(Reason::Budget);
        }
        self.keys.insert(key.clone());
        self.key_order.push(key.clone());
        Ok(())
    }

    /// Count `report`'s key, then keep it for the next take. The write it reports has already
    /// landed, so a `BUDGET` here is for the caller's savepoint to undo. Only a store's write
    /// calls it, with the reports the writer handed the write.
    pub(super) fn report(&mut self, report: change::Report) -> Result<(), Reason> {
        self.count_key(report.key())?;
        self.reports.push(report);
        Ok(())
    }

    /// The number to tag the next change's inverse with.
    pub(super) fn next_change_no(&mut self) -> u64 {
        self.change_no += 1;
        self.change_no - 1
    }
}

/// How far the round had come: the save's clock, the number the next change takes, and the
/// length of each of the transaction's logs.
pub(crate) struct Savepoint {
    round_index: u64,
    world_time: u64,
    state_rev: u64,
    last_round_at: String,
    change_no: u64,
    key_count: usize,
    report_count: usize,
    taken_count: usize,
    memory_count: usize,
    memory_writes: u64,
}

impl ecs::World {
    /// Open a round on this world that may change `max_state_keys_mutated` keys and write
    /// `max_memory_writes` memories. Opening it on writes not yet accepted would forget what the
    /// round counted, so that panics in every build.
    pub(crate) fn open_round(&mut self, max_state_keys_mutated: u64, max_memory_writes: u64) {
        let transaction = &mut self.transaction;
        assert!(
            transaction.change_no == 0,
            "a round opened on unaccepted writes"
        );
        transaction.limits = Some(Limits {
            keys: usize::try_from(max_state_keys_mutated).unwrap_or(usize::MAX),
            memory_writes: max_memory_writes,
        });
    }

    pub(crate) fn build_savepoint(&self) -> Savepoint {
        let (save, transaction) = (&self.save, &self.transaction);
        Savepoint {
            round_index: save.round_index,
            world_time: save.world_time,
            state_rev: save.state_rev,
            last_round_at: save.last_round_at.clone(),
            change_no: transaction.change_no,
            key_count: transaction.key_order.len(),
            report_count: transaction.reports.len(),
            taken_count: transaction.taken_count,
            memory_count: transaction.memories.len(),
            memory_writes: transaction.memory_writes,
        }
    }

    /// Undo, in every store, each change made since `point`, put the clock back, and cut the
    /// transaction back to it. The round's limits stay.
    pub(crate) fn rollback(&mut self, point: Savepoint) {
        for history in self.history_mut() {
            history.undo_to(point.change_no);
        }
        let save = &mut self.save;
        save.round_index = point.round_index;
        save.world_time = point.world_time;
        save.state_rev = point.state_rev;
        save.last_round_at = point.last_round_at;
        let transaction = &mut self.transaction;
        transaction.change_no = point.change_no;
        for key in transaction.key_order.drain(point.key_count..) {
            transaction.keys.remove(&key);
        }
        transaction.reports.truncate(point.report_count);
        transaction.taken_count = point.taken_count;
        transaction.memories.truncate(point.memory_count);
        transaction.memory_writes = point.memory_writes;
    }

    /// Every collection's stores, as the histories a rollback undoes and an accept clears.
    fn history_mut(&mut self) -> impl Iterator<Item = &mut dyn undo::History> {
        let save = &mut self.save;
        (save.actors.history_mut().into_iter())
            .chain(save.places.history_mut())
            .chain(save.paths.history_mut())
            .chain(save.stories.history_mut())
            .chain(save.globals.history_mut())
    }

    /// What the writes since the last take reported, in the order they were made. The counted
    /// keys stay.
    pub(crate) fn take_reports(&mut self) -> Vec<change::Report> {
        let transaction = &mut self.transaction;
        let reports = transaction.reports[transaction.taken_count..].to_vec();
        transaction.taken_count = transaction.reports.len();
        reports
    }

    pub(crate) fn take_memories(&mut self) -> Vec<MemoryLine> {
        std::mem::take(&mut self.transaction.memories)
    }

    /// Count `key` toward the budget apart from a write: for a cost of 0, or before the write that
    /// reports it.
    pub(crate) fn count_key(&mut self, key: &change::Key) -> Result<(), Reason> {
        self.transaction.count_key(key)
    }

    /// Count one memory write: `BUDGET` past the round's limit.
    pub(crate) fn count_memory_write(&mut self) -> Result<(), Reason> {
        let transaction = &mut self.transaction;
        let limit = transaction
            .limits
            .map_or(u64::MAX, |limits| limits.memory_writes);
        if transaction.memory_writes >= limit {
            return Err(Reason::Budget);
        }
        transaction.memory_writes += 1;
        Ok(())
    }

    pub(crate) fn push_memory(&mut self, line: MemoryLine) {
        self.transaction.memories.push(line);
    }

    /// Close the round: every store forgets its inverses, and the transaction goes back to rest.
    pub fn accept(&mut self) {
        for history in self.history_mut() {
            history.clear();
        }
        self.transaction = Transaction::default();
    }
}

#[cfg(test)]
impl ecs::World {
    /// How many keys the round has counted toward the budget.
    pub(crate) fn read_key_count(&self) -> usize {
        self.transaction.key_order.len()
    }
}

#[cfg(test)]
mod tests {
    use crate::ecs::{self, component};
    use crate::pack_defs::entity::ActorId;
    use crate::store::save;
    use crate::testing;

    #[test]
    fn a_rollback_takes_an_added_actor_off_every_store_it_was_put_on() {
        let (defs, save) = testing::load_docks();
        let world = &mut ecs::World::new(save);
        let budget = &defs.budget;
        world.open_round(budget.max_state_keys_mutated, budget.max_memory_writes);
        let before = save::emit(world).unwrap();
        let point = world.build_savepoint();
        let nell = ActorId::from("nell");
        world
            .actors_mut()
            .add_actor(&nell, component::ControlType::Npc, "docks_shop");
        assert!(world.actors().contains(&nell), "Nell is added");
        world.rollback(point);
        let after = save::emit(world).unwrap();
        assert_eq!(after, before, "her control type and place both go");
    }
}
