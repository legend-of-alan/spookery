//! Commit rounds on a session: the queued round, a heartbeat's round, and the idle rounds due while
//! no player is present.

use crate::game::ecs::Rollback;
use crate::game::pack_defs;
use crate::game::Presence;
use crate::round;
use crate::round::stages::record;
use crate::storage;
use crate::storage::writer;
use crate::utc;
use crate::Reason;

use super::Session;

/// What becomes of a round that changes nothing but the clock.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EmptyTickPolicy {
    Commit,
    Skip,
}

impl Session {
    /// Commit the queue as one round with the PCs in `presence` present, even when it is empty. The
    /// round keeps the world's `last_round_at`.
    pub fn commit_round(&mut self, presence: &Presence) -> Result<round::Output, Reason> {
        let timestamp_utc = self.world().last_round_at.clone();
        self.commit_round_at(presence, &timestamp_utc)
    }

    /// Run the queue as one round with the PCs in `presence` present, with `last_round_at` set to
    /// the later of `now_unix_secs` and the world's, so a clock that steps back never moves it back.
    /// A `last_round_at` not in the form a round writes counts as the epoch. An empty tick, a round
    /// with a player present that changes nothing but the clock, stays in memory: it writes nothing
    /// and takes no write lock. It is `None`, or an output with only its `npc_decisions` when it has
    /// some. `Err` leaves the world and the queue as they were.
    pub fn run_round(
        &mut self,
        presence: &Presence,
        now_unix_secs: u64,
    ) -> Result<Option<round::Output>, Reason> {
        let last_round_unix_secs = utc::parse(&self.world().last_round_at).unwrap_or(0);
        let timestamp_utc = utc::format(now_unix_secs.max(last_round_unix_secs))?;
        let empty_tick_policy = if presence.players > 0 {
            EmptyTickPolicy::Skip
        } else {
            EmptyTickPolicy::Commit
        };
        self.run_round_at(presence, &timestamp_utc, empty_tick_policy)
    }

    /// Commit the idle rounds due at `now_unix_secs`, with no player present, each with
    /// `last_round_at` set to that time. None are due until `round_every_real_seconds` have passed
    /// since `last_round_at`. Then a downtime under an hour commits one round, and a longer one the
    /// rounds its whole hours earn. The first round commits any intents still queued. `SCHEMA` when
    /// `last_round_at` is not a time at or after the epoch in exactly the form a round writes.
    pub fn commit_due_idle_rounds(
        &mut self,
        now_unix_secs: u64,
    ) -> Result<Vec<round::Output>, Reason> {
        let last_round_unix_secs = utc::parse(&self.world().last_round_at).ok_or(Reason::Schema)?;
        let elapsed_secs = now_unix_secs.saturating_sub(last_round_unix_secs);
        if elapsed_secs < self.defs().world.time.round_every_real_seconds {
            return Ok(Vec::new());
        }
        let downtime_hours = elapsed_secs / 3600;
        let round_count = if downtime_hours == 0 {
            1
        } else {
            count_idle_rounds(&self.defs().world.time, downtime_hours)?.max(1)
        };
        let timestamp_utc = utc::format(now_unix_secs)?;
        let nobody = Presence::default();
        (0..round_count)
            .map(|_| self.commit_round_at(&nobody, &timestamp_utc))
            .collect()
    }

    /// Commit the queue as one round, with `last_round_at` set to `timestamp_utc`, even when it is
    /// empty.
    fn commit_round_at(
        &mut self,
        presence: &Presence,
        timestamp_utc: &str,
    ) -> Result<round::Output, Reason> {
        let output = self.run_round_at(presence, timestamp_utc, EmptyTickPolicy::Commit)?;
        Ok(output.expect("a round that is not skipped commits"))
    }

    /// Run the queue with `round::run` and commit the round, with `last_round_at` set to
    /// `timestamp_utc`, unless it is an empty one to skip, whose output `run_round` describes. `Ok`
    /// leaves the queue empty. A failure leaves the world and the queue as they were. Only this runs
    /// rounds on the session's world.
    fn run_round_at(
        &mut self,
        presence: &Presence,
        timestamp_utc: &str,
        empty_tick_policy: EmptyTickPolicy,
    ) -> Result<Option<round::Output>, Reason> {
        if self.pending.is_checkpoint_unwritten {
            let write_guard = storage::lock::take_write(&self.root, self.lock())?;
            writer::write_latest_checkpoint(&self.root, self.world(), &write_guard)?;
            self.pending.is_checkpoint_unwritten = false;
        }
        let progress_before = self.world().read_progress();
        let (defs, mut world) = self.instance.split_mut();
        let result = round::run(
            defs,
            &mut world,
            presence,
            timestamp_utc,
            &self.queue,
            |round, time, queue| {
                if empty_tick_policy == EmptyTickPolicy::Skip
                    && queue.is_empty()
                    && round.is_empty()
                {
                    let npc_decisions = std::mem::take(&mut round.npc_decisions);
                    return Ok((!npc_decisions.is_empty()).then(|| round::Output {
                        npc_decisions,
                        ..round::Output::default()
                    }));
                }
                let write_guard = storage::lock::take_write(&self.root, &self.lock)?;
                let (mut output, line_round) = record::run(round, time, queue);
                output.commit = Some(writer::commit_round(
                    &self.root,
                    round.defs,
                    &mut round.world,
                    line_round,
                    &mut self.pending,
                    self.trim_after,
                    &write_guard,
                )?);
                Ok(Some(output))
            },
        )?;
        if (result.as_ref()).is_some_and(|output| output.commit.is_some()) {
            self.progress_before_empty_ticks = None;
            self.queue.clear();
        } else if self.progress_before_empty_ticks.is_none() {
            self.progress_before_empty_ticks = Some(progress_before);
        }
        Ok(result)
    }
}

/// How many rounds `downtime_hours` with no player present earn, within `time`'s caps.
fn count_idle_rounds(time: &pack_defs::world::Time, downtime_hours: u64) -> Result<u64, Reason> {
    let round_every_secs = time.round_every_real_seconds;
    let idle_ticks = time.idle_ticks_per_round;
    if round_every_secs == 0 || idle_ticks == 0 {
        return Err(Reason::Schema);
    }
    let downtime_secs = downtime_hours.checked_mul(3600).ok_or(Reason::OutOfRange)?;
    let rounds_by_interval = downtime_secs.div_ceil(round_every_secs);
    let max_idle_ticks = time
        .idle_max_ticks_per_real_hour
        .checked_mul(downtime_hours)
        .ok_or(Reason::OutOfRange)?;
    let rounds_by_ticks = max_idle_ticks / idle_ticks;
    let max_rounds = time.idle_catchup_max_rounds;
    Ok(rounds_by_interval.min(max_rounds).min(rounds_by_ticks))
}
