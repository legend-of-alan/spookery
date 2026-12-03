//! Write the round line and commit a live round.

use std::path::Path;

use crate::intent::Intent;
use crate::store;
use crate::store::lock::WriteGuard;
use crate::store::records::{PendingLine, RoundRecord};
use crate::Reason;

use crate::round;
use crate::round::stages::recipient_filter;

/// What the round showed, its reports taken off the ledger. A live round adds its commit outcome.
pub(crate) fn take_output(round: &mut round::Round<'_>) -> round::Output {
    let mut output = round::Output {
        reports: std::mem::take(&mut round.ledger.reports),
        dice: round.ledger.dice.clone(),
        changed_keys: Vec::new(),
        lines: Vec::new(),
        seen: Vec::new(),
        effects: round.ledger.effects.clone(),
        commit: None,
    };
    recipient_filter::run(round, &mut output);
    output
}

/// Write the record of `round`, which played `queue`, and commit it to the pack at `root`
/// under `write_guard`, through `pending`.
pub(crate) fn run(
    round: &mut round::Round<'_>,
    root: &Path,
    time: round::Time,
    queue: &[Intent],
    fast_forward: bool,
    pending: &mut PendingLine,
    write_guard: &WriteGuard,
) -> Result<round::Output, Reason> {
    let mut output = take_output(round);
    let record = build_record(round, time, queue, fast_forward);
    output.commit = Some(store::commit_round(
        root,
        round.defs,
        &mut round.world,
        record,
        pending,
        write_guard,
    )?);
    Ok(output)
}

/// The record of `round`, which played `queue`, its ledger taken. Its memory lines are read when
/// it joins a line.
pub(crate) fn build_record(
    round: &mut round::Round<'_>,
    time: round::Time,
    queue: &[Intent],
    fast_forward: bool,
) -> RoundRecord {
    let ledger = std::mem::take(&mut round.ledger);
    RoundRecord {
        round_index: time.round_index,
        world_time_before: time.world_time_before,
        world_time_after: time.world_time_after,
        presence_players: round.presence.players,
        actors_present: round.presence.actors_present.clone(),
        last_round_at: round.world.last_round_at.clone(),
        intents: queue.to_vec(),
        refused: ledger.refusals,
        effects: ledger.effects,
        fast_forward,
        dice: ledger.dice,
        extra_steps: ledger.extra_steps,
        memories: Vec::new(),
    }
}
