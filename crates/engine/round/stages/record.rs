//! Take a round's output and its record off its ledger.

use crate::intent::Intent;
use crate::storage::journal::line;

use crate::round;
use crate::round::stages::advance;
use crate::round::stages::recipient_filter;

/// What the round showed, its reports taken off the ledger. A live round adds its commit output.
pub(crate) fn take_output(round: &mut round::Round<'_>) -> round::Output {
    let is_engine_habits_only = round.is_engine_habits_only();
    let mut output = round::Output {
        reports: std::mem::take(&mut round.ledger.reports),
        player_verbs: std::mem::take(&mut round.ledger.player_verbs),
        dice: round.ledger.dice.clone(),
        changed_keys: Vec::new(),
        texts: Vec::new(),
        seen: Vec::new(),
        npc_decisions: std::mem::take(&mut round.npc_decisions),
        is_engine_habits_only,
        effects: round.ledger.effects.clone(),
        commit: None,
    };
    recipient_filter::run(round, &mut output);
    output
}

/// What `round` showed after running `queue`, and its `line::Round` for the caller to commit.
pub(crate) fn run(
    round: &mut round::Round<'_>,
    time: advance::Time,
    queue: &[Intent],
) -> (round::Output, line::Round) {
    let output = take_output(round);
    let line_round = take(round, time, queue);
    (output, line_round)
}

/// The `line::Round` of `round`, which ran `queue`, its ledger taken. Its memory lines are
/// read when it joins a line.
pub(crate) fn take(
    round: &mut round::Round<'_>,
    time: advance::Time,
    queue: &[Intent],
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
        dice: ledger.dice,
        extra_steps: ledger.extra_steps,
        shown_hash: String::new(),
    }
}
