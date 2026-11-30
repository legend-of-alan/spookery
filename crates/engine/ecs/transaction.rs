//! The round's transaction: the keys counted toward the budget, each change for the next take,
//! the memory lines, the change number each store's inverses are tagged with, and the savepoints
//! a refused action rolls back to.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use super::change::{self, Change, ChangeValue};
use super::component::{meter, Meter, Modifier};
use super::{entity, undo, MemoryLine, Reader};
use crate::ecs;
use crate::pack_defs;
use crate::Reason;

/// What the round's writes owe it: the keys counted toward the budget, in the order they were
/// counted, each change for the next take, the memory lines, and the number the next inverse is
/// tagged with. At rest it has no limits and no change made.
#[derive(Default)]
pub(crate) struct Transaction {
    /// The round's limits, or `None` at rest.
    limits: Option<Limits>,
    keys: BTreeSet<change::Key>,
    key_order: Vec<change::Key>,
    changes: Vec<change::Report>,
    taken: usize,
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
        self.changes.push(report);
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
    keys: usize,
    changes: usize,
    taken: usize,
    memories: usize,
    memory_writes: u64,
}

impl ecs::World {
    /// Open a round on this save under its defs' budget. Opening it on writes not yet accepted
    /// would forget what the round counted, so that panics in every build.
    pub(crate) fn open_round(&mut self) {
        let budget = &self.defs.budget;
        let transaction = &mut self.transaction;
        assert!(
            transaction.change_no == 0,
            "a round opened on unaccepted writes"
        );
        transaction.limits = Some(Limits {
            keys: usize::try_from(budget.max_state_keys_mutated).unwrap_or(usize::MAX),
            memory_writes: budget.max_memory_writes,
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
            keys: transaction.key_order.len(),
            changes: transaction.changes.len(),
            taken: transaction.taken,
            memories: transaction.memories.len(),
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
        for key in transaction.key_order.drain(point.keys..) {
            transaction.keys.remove(&key);
        }
        transaction.changes.truncate(point.changes);
        transaction.taken = point.taken;
        transaction.memories.truncate(point.memories);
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

    /// The changes since the last take, one per key from its first value to its last, less the
    /// keys that came back to where they were, in key order. A meter reads as rules read it,
    /// before its first write since the last take and now. The counted keys stay.
    pub(crate) fn take_changes(&mut self) -> Vec<Change> {
        let transaction = &self.transaction;
        let mut net = BTreeMap::new();
        let mut meters_before: BTreeMap<_, (Option<Option<&Meter>>, Option<_>)> = BTreeMap::new();
        for report in &transaction.changes[transaction.taken..] {
            match report {
                change::Report::Change(change) => match net.entry(change.key.clone()) {
                    Entry::Vacant(entry) => {
                        entry.insert(change.clone());
                    }
                    Entry::Occupied(mut entry) => entry.get_mut().after = change.after.clone(),
                },
                change::Report::Meter(key, meter) => {
                    (meters_before.entry(key).or_default().0).get_or_insert(meter.as_ref());
                }
                change::Report::Modifiers(key, sum) => {
                    (meters_before.entry(key).or_default().1).get_or_insert(*sum);
                }
            }
        }
        for (key, (previous, sum)) in meters_before {
            net.insert(key.clone(), self.read_meter_change(key, previous, sum));
        }
        self.transaction.taken = self.transaction.changes.len();
        let moved = net
            .into_values()
            .filter(|change| change.before != change.after);
        moved.collect()
    }

    /// Meter `key`'s change as rules read it: before, from `previous` and `sum` where a write
    /// handed them over and from the meter as it is where none did; and as it is now.
    fn read_meter_change(
        &self,
        key: &change::Key,
        previous: Option<Option<&Meter>>,
        sum: Option<Result<i64, Reason>>,
    ) -> Change {
        let (defs, save) = (&*self.defs, &self.save);
        let (entity_id, entry_id) = (&key.entity_id, key.entry_id.as_deref().unwrap_or_default());
        let def = defs.get_meter_def(entity_id.as_ref(), entry_id);
        let meter_now = entity::in_collection!(entity_id, [&save], |entities, id| {
            Reader::new(entities, defs)
                .get::<Meter>(id)
                .get_or_base(entry_id)
        });
        let sum_now = match entity_id {
            pack_defs::entity::Id::Actor(actor_id) => {
                self.actors().get::<Modifier>(actor_id).sum(entry_id)
            }
            _ => Ok(0),
        };
        let build_value = |meter: Option<&Meter>, sum: Result<i64, Reason>| {
            let value = (def.zip(meter).ok_or(Reason::UnknownId))
                .and_then(|(def, meter)| meter::clamp_value(def, meter, sum?));
            value.ok().map(ChangeValue::Number)
        };
        let before = build_value(
            previous.unwrap_or(meter_now.as_ref()),
            sum.unwrap_or(sum_now),
        );
        Change::new(
            key.clone(),
            before,
            build_value(meter_now.as_ref(), sum_now),
        )
    }

    pub(crate) fn take_memories(&mut self) -> Vec<MemoryLine> {
        std::mem::take(&mut self.transaction.memories)
    }

    /// Count `key` with no write of its own: a cost of 0 still takes a key of the budget.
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
    use std::path::Path;
    use std::sync::Arc;

    use crate::ecs::component::meter::Meter;
    use crate::ecs::{self, component};
    use crate::pack_defs::entity::{ActorId, PathId, PlaceId, StoryId};
    use crate::pack_defs::{self, PackDefs};
    use crate::store::save;
    use crate::{loader, Reason};

    const DOCKS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/packs/docks");

    /// The docks save on disk, read against `defs`.
    fn load_docks_world(defs: PackDefs) -> ecs::World {
        let save_path = Path::new(DOCKS_DIR).join(save::FILE);
        let text = std::fs::read_to_string(save_path).expect("the docks save");
        ecs::World::new(save::parse(&text).expect("the save reads"), Arc::new(defs))
    }

    #[test]
    fn a_meter_that_comes_back_inside_one_take_is_not_taken_and_stays_counted() {
        use crate::ecs::component::modifier::{self, Modifier};
        let mut defs = loader::load(Path::new(DOCKS_DIR)).expect("the docks defs");
        let fatigue = pack_defs::modifier::Def {
            meter_id: "rest".to_string(),
            max_stacks: 1,
            hidden: false,
        };
        defs.modifiers.insert("fatigue".to_string(), fatigue);
        let mut world = load_docks_world(defs);
        world.open_round();
        let mira = ActorId::from("mira");
        for delta in [-1, 1] {
            let shifted = world
                .actors_mut()
                .get_mut::<Meter>(&mira)
                .shift("rest", delta);
            shifted.expect("rest moves");
        }
        assert_eq!(modifier::read_value(world.actors(), &mira, "rest"), Ok(3));
        assert_eq!(
            world.take_changes(),
            [],
            "the key that came back is dropped"
        );
        assert_eq!(world.read_key_count(), 1, "and still counted");
        let lowers = Modifier {
            meter_id: "rest".to_string(),
            until: 99,
            max_ticks: 99,
            stacks: vec![-2],
        };
        let put = (world.actors_mut().get_mut::<Modifier>(&mira)).set("fatigue", Some(lowers));
        put.unwrap();
        assert_eq!(modifier::read_value(world.actors(), &mira, "rest"), Ok(1));
        let taken = (world.actors_mut().get_mut::<Modifier>(&mira)).set("fatigue", None);
        taken.unwrap();
        let changes = world.take_changes();
        assert_eq!(changes, [], "the meter and the modifier are dropped");
        assert_eq!(
            world.read_key_count(),
            2,
            "the meter's key was counted already; the modifier's key is new"
        );
    }

    #[test]
    fn a_rollback_takes_an_added_actor_off_every_store_it_was_put_on() {
        let world = &mut load_docks_world(loader::load(Path::new(DOCKS_DIR)).unwrap());
        world.open_round();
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

    #[test]
    fn a_flag_goes_only_on_a_place_path_or_story_the_pack_defines() {
        let world = &mut load_docks_world(loader::load(Path::new(DOCKS_DIR)).unwrap());
        world.open_round();
        let before = save::emit(world).unwrap();
        let place = world
            .places_mut()
            .get_mut::<component::Flag>(&PlaceId::from("nowhere"))
            .set("lit", true);
        assert_eq!(
            place,
            Err(Reason::UnknownId),
            "the pack has no place nowhere"
        );
        let path = world
            .paths_mut()
            .get_mut::<component::Flag>(&PathId::from("nowhere"))
            .set("open", true);
        assert_eq!(path, Err(Reason::UnknownId), "the pack has no path nowhere");
        let story = world
            .stories_mut()
            .get_mut::<component::Flag>(&StoryId::from("nowhere"))
            .set("lit", true);
        assert_eq!(
            story,
            Err(Reason::UnknownId),
            "the pack has no story nowhere"
        );
        assert_eq!(save::emit(world).unwrap(), before, "the save is unchanged");
    }
}
