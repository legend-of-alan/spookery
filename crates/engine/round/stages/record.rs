//! Write the round line and commit a live round.

use std::path::Path;

use crate::canon::Canon;
use crate::intent::Intent;
use crate::store::lock::WriteGuard;
use crate::store::records::RoundRecord;
use crate::store::{self, RULES_REV};
use crate::Reason;

use crate::ecs;
use crate::ecs::Presence;
use crate::round::stages::{self, recipient_filter};
use crate::round::{self, Ledger};

/// What the round showed. A live round adds its commit outcome.
pub(crate) fn take_output(
    canon: &Canon,
    world: &ecs::World,
    presence: &Presence,
    ledger: &mut Ledger,
) -> round::Output {
    let mut output = round::Output {
        reports: std::mem::take(&mut ledger.reports),
        dice: ledger.dice.clone(),
        changed_keys: Vec::new(),
        lines: Vec::new(),
        seen: Vec::new(),
        effects: ledger.effects.clone(),
        commit: None,
    };
    recipient_filter::run(
        canon,
        world,
        presence,
        &ledger.changes,
        &ledger.effects,
        &mut output,
    );
    output
}

/// Write the round line for `queue`, played on `world`, and commit it to the pack at `root`
/// under `write`.
pub(crate) fn run(
    root: &Path,
    world: &mut ecs::World,
    staged: stages::Output,
    queue: &[Intent],
    presence: &Presence,
    fast_forward: bool,
    write: &WriteGuard,
) -> Result<round::Output, Reason> {
    let stages::Output { clock, mut ledger } = staged;
    let mut output = take_output(world.canon(), world, presence, &mut ledger);
    let record = RoundRecord {
        round_index: clock.round_index,
        rules_rev: RULES_REV,
        state_rev_before: 0,
        state_rev_after: 0,
        world_time_before: clock.world_time_before,
        world_time_after: clock.world_time_after,
        presence_players: presence.players,
        actors_present: presence.actors_present.clone(),
        last_round_at: world.last_round_at.clone(),
        intents: queue.to_vec(),
        refused: ledger.refused,
        effects: ledger.effects,
        fast_forward,
        dice: ledger.dice,
        extra_steps: ledger.extra_steps,
        memories: Vec::new(),
        state_hash: String::new(),
        prev: String::new(),
        chain: String::new(),
    };
    output.commit = Some(store::commit_round(root, world, record, write)?);
    Ok(output)
}
