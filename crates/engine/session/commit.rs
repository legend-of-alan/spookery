//! Commit rounds on a session: the queued round, the fast-forward after it, and the idle rounds due
//! while no player is present.

use chrono::{DateTime, SecondsFormat};

use crate::game::entity::component;
use crate::game::pack_defs::{self, entity};
use crate::game::Presence;
use crate::round;
use crate::round::stages::record;
use crate::storage;
use crate::storage::writer;
use crate::Reason;

use super::Session;

impl Session {
    /// Commit the queue as one round with the PCs in `presence` present. The round keeps the
    /// world's `last_round_at`.
    pub fn commit_round(&mut self, presence: &Presence) -> Result<round::Output, Reason> {
        let timestamp_utc = self.world().last_round_at.clone();
        self.commit_round_at(presence, &timestamp_utc, false)
    }

    /// Commit a queued round, then fast-forward while every present PC is busy, each round with
    /// `last_round_at` set to the later of `now_unix_secs` and the world's `last_round_at`, so a
    /// clock that steps back never moves it back. A `last_round_at` not in the form a round writes
    /// counts as the epoch. An empty queue only fast-forwards. `Err` means the queued round did
    /// not commit.
    pub fn commit_then_fast_forward(
        &mut self,
        presence: &Presence,
        now_unix_secs: u64,
    ) -> Result<Vec<round::Output>, Reason> {
        let last_round_unix_secs = parse_utc(&self.world().last_round_at).unwrap_or(0);
        let timestamp_utc = format_utc(now_unix_secs.max(last_round_unix_secs))?;
        let mut outputs = Vec::new();
        let has_queued_round = !self.queue.is_empty();
        if has_queued_round {
            outputs.push(self.commit_round_at(presence, &timestamp_utc, false)?);
        }
        let rounds_committed = u32::from(has_queued_round);
        outputs.extend(self.fast_forward(presence, &timestamp_utc, rounds_committed));
        Ok(outputs)
    }

    /// Commit the idle rounds due at `now_unix_secs`, with no player present, each with
    /// `last_round_at` set to that time. None are due until `round_every_real_seconds` have passed since
    /// `last_round_at`. Then a downtime under an hour commits one round, and a longer one the
    /// rounds its whole hours earn. The first round commits any intents still queued. `SCHEMA` when
    /// `last_round_at` is not a time at or after the epoch in exactly the form a round writes.
    pub fn commit_due_idle_rounds(
        &mut self,
        now_unix_secs: u64,
    ) -> Result<Vec<round::Output>, Reason> {
        let last_round_unix_secs = parse_utc(&self.world().last_round_at).ok_or(Reason::Schema)?;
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
        let timestamp_utc = format_utc(now_unix_secs)?;
        let nobody = Presence::default();
        (0..round_count)
            .map(|_| self.commit_round_at(&nobody, &timestamp_utc, false))
            .collect()
    }

    /// Keep committing rounds while a present PC is still busy. It starts only when every
    /// present PC is busy, and stops at `max_fastforward_rounds`, counting the `rounds_committed`
    /// before this call. A round that fails is rolled back and ends the fast-forward. The rounds
    /// before it stay committed.
    fn fast_forward(
        &mut self,
        presence: &Presence,
        timestamp_utc: &str,
        mut rounds_committed: u32,
    ) -> Vec<round::Output> {
        let max_rounds = self.defs().world.time.max_fastforward_rounds;
        let busy_states = self.list_busy_states(presence);
        if busy_states.is_empty() || busy_states.contains(&false) {
            return Vec::new();
        }
        let mut outputs = Vec::new();
        while u64::from(rounds_committed) < max_rounds
            && self.list_busy_states(presence).contains(&true)
            && self.queue.is_empty()
        {
            match self.commit_round_at(presence, timestamp_utc, true) {
                Ok(output) => outputs.push(output),
                Err(reason) => {
                    let round_index = self.world().round_index + 1;
                    tracing::warn!(code = %reason, round_index, "fast-forward stopped at a failed round");
                    break;
                }
            }
            rounds_committed += 1;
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

    /// Run the queue with `round::run` and commit the round, with `last_round_at` set to
    /// `timestamp_utc`. `Ok` clears the queue. A failure leaves the world and the queue as they
    /// were. Only this writes the session's world.
    fn commit_round_at(
        &mut self,
        presence: &Presence,
        timestamp_utc: &str,
        is_fast_forward: bool,
    ) -> Result<round::Output, Reason> {
        let root = self.root.clone();
        let write_guard = storage::lock::take_write(&root, self.lock())?;
        writer::write_latest_checkpoint(&root, self.world(), &write_guard)?;
        let (defs, mut world) = self.instance.split_mut();
        let pending = &mut self.pending;
        let trim_after = self.trim_after;
        let committed = round::run(
            defs,
            &mut world,
            presence,
            timestamp_utc,
            &self.queue,
            |round, time, queue| {
                let (mut output, line_round) = record::run(round, time, queue, is_fast_forward);
                output.commit = Some(writer::commit_round(
                    &root,
                    round.defs,
                    &mut round.world,
                    line_round,
                    pending,
                    trim_after,
                    &write_guard,
                )?);
                Ok(output)
            },
        );
        if committed.is_ok() {
            self.queue.clear();
        }
        committed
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

/// `timestamp_utc` as Unix seconds, when it is a time at or after the epoch in exactly the form
/// `format_utc` writes.
fn parse_utc(timestamp_utc: &str) -> Option<u64> {
    DateTime::parse_from_rfc3339(timestamp_utc)
        .ok()
        .and_then(|date_time| u64::try_from(date_time.timestamp()).ok())
        .filter(|&secs| format_utc(secs).as_deref() == Ok(timestamp_utc))
}

/// `unix_secs` as `last_round_at` stores it: RFC 3339 with whole seconds and `Z`, such as
/// `2026-01-01T00:00:00Z`. `OUT_OF_RANGE` when it is past the last time chrono can write.
pub(crate) fn format_utc(unix_secs: u64) -> Result<String, Reason> {
    let date_time = i64::try_from(unix_secs)
        .ok()
        .and_then(|secs| DateTime::from_timestamp(secs, 0))
        .ok_or(Reason::OutOfRange)?;
    Ok(date_time.to_rfc3339_opts(SecondsFormat::Secs, true))
}
