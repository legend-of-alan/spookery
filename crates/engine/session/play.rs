//! Play rounds on a session: commit them live, fast-forward and idle, or replay a journal round.

use crate::entity;
use crate::game::{component, Presence};
use crate::intent::Intent;
use crate::pack_defs::budget::Budget;
use crate::round;
use crate::round::stages::record;
use crate::store;
use crate::Reason;

use super::Session;

impl Session {
    /// Play the queue with the PCs in `presence` present, and commit the round.
    pub fn play(&mut self, presence: &Presence, now_wall: &str) -> Result<round::Output, Reason> {
        self.commit_round(presence, now_wall, false)
    }

    /// Commit a queued round, then fast-forward while every present PC is busy.
    /// An empty queue only fast-forwards. `Err` means the queued round did not commit.
    pub fn commit_then_fast_forward(
        &mut self,
        presence: &Presence,
        wall: &str,
    ) -> Result<Vec<round::Output>, Reason> {
        let mut outputs = Vec::new();
        let has_queued_round = !self.queue.is_empty();
        if has_queued_round {
            outputs.push(self.play(presence, wall)?);
        }
        let rounds_played = u32::from(has_queued_round);
        outputs.extend(self.fast_forward(presence, wall, rounds_played));
        Ok(outputs)
    }

    /// Play the rounds `downtime_hours` of downtime earn, with no player present. A short
    /// downtime plays one. The first round plays any intents still queued.
    pub fn play_idle(&mut self, now_wall: &str, downtime_hours: u64) -> Result<(), Reason> {
        let rounds = if downtime_hours == 0 {
            1
        } else {
            count_idle_rounds(self.budget(), downtime_hours)?.max(1)
        };
        let empty = Presence::default();
        for _ in 0..rounds {
            self.commit_round(&empty, now_wall, false)?;
        }
        Ok(())
    }

    /// Keep playing while a present PC is still busy. It starts only when every
    /// present PC is busy, and stops at `max_fastforward_rounds`, counting the `rounds_played`
    /// before this call. A round that fails is rolled back and ends the fast-forward. The rounds
    /// before it stay committed.
    fn fast_forward(
        &mut self,
        presence: &Presence,
        wall: &str,
        mut rounds_played: u32,
    ) -> Vec<round::Output> {
        let max_rounds = self.budget().max_fastforward_rounds;
        let busy_states = self.list_busy_states(presence);
        if busy_states.is_empty() || busy_states.contains(&false) {
            return Vec::new();
        }
        let mut outputs = Vec::new();
        while u64::from(rounds_played) < max_rounds
            && self.list_busy_states(presence).contains(&true)
            && self.queue.is_empty()
        {
            match self.commit_round(presence, wall, true) {
                Ok(output) => outputs.push(output),
                Err(reason) => {
                    let round_index = self.world().round_index + 1;
                    tracing::warn!(code = %reason, round_index, "fast-forward stopped at a failed round");
                    break;
                }
            }
            rounds_played += 1;
        }
        outputs
    }

    /// Whether each present PC is busy at the current world time.
    fn list_busy_states(&self, presence: &Presence) -> Vec<bool> {
        let world = self.world();
        presence
            .actors_present
            .iter()
            .map(|id| {
                let entity_id = entity::Id::Actor(id.clone());
                (world.reader().get::<component::Act>(&entity_id)).is_busy(world.world_time)
            })
            .collect()
    }

    /// Play the queue and commit the round. A failure taking the write guard or writing the
    /// latest checkpoint leaves the world and the queue as they were.
    fn commit_round(
        &mut self,
        presence: &Presence,
        wall: &str,
        is_fast_forward: bool,
    ) -> Result<round::Output, Reason> {
        let root = self.root.clone();
        let write_guard = store::lock::take_write(&root, self.lock())?;
        store::write_latest_checkpoint(&root, self.world(), &write_guard)?;
        self.play_or_rollback(presence, wall, None, |round, time, queue| {
            record::run(round, &root, time, queue, is_fast_forward, &write_guard)
        })
    }
}

impl Session<()> {
    /// Play the queue a journal round record kept, in memory, with the presence it recorded and
    /// at its `wall`.
    pub(crate) fn replay_round(
        &mut self,
        presence: &Presence,
        wall: &str,
        queue: &[Intent],
    ) -> Result<round::Output, Reason> {
        self.play_or_rollback(presence, wall, Some(queue), |round, _, _| {
            let output = record::take_output(round);
            round.world.bump_state_rev()?;
            Ok(output)
        })
    }
}

impl<Lock> Session<Lock> {
    /// Open a round on the world, play its stages on `queue`, or the session's queue when it is
    /// `None`, with the PCs in `presence` present at `wall`, and pass the round, its time and
    /// the queue to `record_stage`. `Ok` keeps the round and clears the session's queue. `Err`
    /// rolls the world back to where the round opened, clock included, and keeps the queue.
    /// Either way the round closes. Only this and `migrate` write the session's world.
    fn play_or_rollback<T>(
        &mut self,
        presence: &Presence,
        wall: &str,
        queue: Option<&[Intent]>,
        record_stage: impl FnOnce(&mut round::Round<'_>, round::Time, &[Intent]) -> Result<T, Reason>,
    ) -> Result<T, Reason> {
        let (defs, mut world) = self.instance.split_mut();
        world.open_round(defs.budget.max_state_keys_mutated);
        let savepoint = world.build_savepoint();
        let queue = queue.unwrap_or(&self.queue);
        let played = round::run_stages(defs, &mut world, presence, wall, queue)
            .and_then(|(mut round, time)| record_stage(&mut round, time, queue));
        match &played {
            Ok(_) => self.queue.clear(),
            Err(_) => world.rollback(savepoint),
        }
        world.accept();
        played
    }
}

/// How many rounds `downtime_hours` with no player present earn, within the budget's caps.
fn count_idle_rounds(budget: &Budget, downtime_hours: u64) -> Result<u64, Reason> {
    let round_every_secs = budget.round_every_real_seconds;
    let idle_ticks = budget.idle_ticks_per_round;
    if round_every_secs == 0 || idle_ticks == 0 {
        return Err(Reason::Schema);
    }
    let downtime_secs = downtime_hours.checked_mul(3600).ok_or(Reason::OutOfRange)?;
    let rounds_by_interval = downtime_secs.div_ceil(round_every_secs);
    let max_idle_ticks = budget
        .idle_max_ticks_per_real_hour
        .checked_mul(downtime_hours)
        .ok_or(Reason::OutOfRange)?;
    let rounds_by_ticks = max_idle_ticks / idle_ticks;
    let max_rounds = budget.idle_catchup_max_rounds;
    Ok(rounds_by_interval.min(max_rounds).min(rounds_by_ticks))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::store::durability;
    use crate::testing;
    use crate::Presence;

    #[test]
    fn a_failed_fast_forward_round_keeps_the_committed_round_and_the_travel_ends_later() {
        let root = testing::copy_pack("docks", "fast-forward-fail");
        let _clear = durability::injected_fault::Guard;
        let map_path = root.join("world/map.yaml");
        let original = fs::read_to_string(&map_path).unwrap();
        let edited = original.replace(
            "  - path: docks_shop <-> docks_street\n",
            "  - path: docks_shop <-> docks_street\n    cost:\n      ticks: 10\n",
        );
        assert_ne!(edited, original, "docks_shop <-> docks_street moved");
        fs::write(&map_path, edited).unwrap();
        testing::append(&root.join("pack.yaml"), "checkpoint_every: 1\n");
        testing::match_save_to_pack(&root);
        let presence = Presence {
            players: 1,
            actors_present: vec!["rowan".into()],
        };
        let mut session = testing::resume(&root);
        let wall = session.world().last_round_at.clone();
        session
            .queue_player_verb(&presence, &"rowan".into(), "travel", Some("docks_street"))
            .unwrap();

        durability::injected_fault::arm("bundle-0001.jsonl");
        let outputs = session.commit_then_fast_forward(&presence, &wall).unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(session.world().round_index, 1);
        assert!(testing::is_busy(session.world(), "rowan"));
        assert_eq!(
            testing::read_position_text(session.world(), "rowan"),
            "path:docks_shop.docks_street"
        );

        let outputs = session.commit_then_fast_forward(&presence, &wall).unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(session.world().round_index, 2);
        assert!(!testing::is_busy(session.world(), "rowan"));
        assert_eq!(
            testing::read_position_text(session.world(), "rowan"),
            "docks_street"
        );
        drop(session);
        crate::verification::run(&root, None).unwrap();
        let _ = fs::remove_dir_all(&root);
    }
}
