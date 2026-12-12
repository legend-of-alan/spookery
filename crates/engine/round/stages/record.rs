//! Take a round's output and its record off its ledger.

use crate::intent::Intent;
use crate::storage::journal::line;

use crate::round;
use crate::round::stages::advance;
use crate::round::stages::recipient_filter;

/// What the round showed, its reports taken off the ledger. A live round adds its commit outcome.
pub(crate) fn take_output(round: &mut round::Round<'_>) -> round::Output {
    let mut output = round::Output {
        reports: std::mem::take(&mut round.ledger.reports),
        dice: round.ledger.dice.clone(),
        changed_keys: Vec::new(),
        texts: Vec::new(),
        seen: Vec::new(),
        effects: round.ledger.effects.clone(),
        commit: None,
    };
    recipient_filter::run(round, &mut output);
    output
}

/// What `round` showed after playing `queue`, and its `line::Round` for the caller to commit.
pub(crate) fn run(
    round: &mut round::Round<'_>,
    time: advance::Time,
    queue: &[Intent],
    fast_forward: bool,
) -> (round::Output, line::Round) {
    let output = take_output(round);
    let line_round = take(round, time, queue, fast_forward);
    (output, line_round)
}

/// The `line::Round` of `round`, which played `queue`, its ledger taken. Its memory lines are
/// read when it joins a line.
pub(crate) fn take(
    round: &mut round::Round<'_>,
    time: advance::Time,
    queue: &[Intent],
    fast_forward: bool,
) -> line::Round {
    let ledger = std::mem::take(&mut round.ledger);
    line::Round {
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
