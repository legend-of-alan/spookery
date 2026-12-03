//! Take a round's output and its record off its ledger.

use crate::intent::Intent;
use crate::store::records::RoundRecord;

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

/// What `round`, which played `queue`, showed and its record, for the caller to commit.
pub(crate) fn run(
    round: &mut round::Round<'_>,
    time: round::Time,
    queue: &[Intent],
    fast_forward: bool,
) -> (round::Output, RoundRecord) {
    let output = take_output(round);
    let record = take_record(round, time, queue, fast_forward);
    (output, record)
}

/// The record of `round`, which played `queue`, its ledger taken. Its memory lines are read when
/// it joins a line.
pub(crate) fn take_record(
    round: &mut round::Round<'_>,
    time: round::Time,
    queue: &[Intent],
    fast_forward: bool,
) -> RoundRecord {
    let ledger = std::mem::take(&mut round.ledger);
    RoundRecord {
        round_index: time.round_index,
        presence_players: round.presence.players,
        actors_present: round.presence.actors_present.clone(),
        last_round_at: round.world.last_round_at.clone(),
        intents: queue.to_vec(),
        refused: ledger.refusals,
        effects: ledger.effects,
        fast_forward,
        dice: ledger.dice,
        extra_steps: ledger.extra_steps,
        shown_hash: String::new(),
    }
}
