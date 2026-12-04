//! The stages of one round, played in order on a world with a round open.

pub(crate) mod dice;
pub(crate) mod ledger;
pub(crate) mod stages;

#[cfg(test)]
mod prop;

pub(crate) use dice::Dice;
pub(crate) use ledger::Ledger;
pub(crate) use stages::advance::Time;

use crate::game::ecs;
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::Intent;
use crate::rules::effect::Effect;
use crate::rules::roll;
use crate::rules::travel;
use crate::rules::visibility::{RecipientLine, ViewerChanges};
use crate::store;
use crate::Reason;

use crate::round::stages::{advance, apply, end, pick, triggers};

/// A round under way, which every stage after `advance` shares.
pub(crate) struct Round<'r> {
    pub world: ecs::Writer<'r, Save>,
    pub defs: &'r PackDefs,
    pub presence: &'r Presence,
    pub dice: Dice,
    pub ledger: Ledger,
}

/// What one round showed. Returned from the engine's round to the host, which sends it on
/// to players, the GM and the digest. `lines` and `seen` are empty when no player was present.
pub struct Output {
    pub reports: Vec<roll::Report>,
    pub dice: Vec<String>,
    pub changed_keys: Vec<String>,
    pub lines: Vec<RecipientLine>,
    pub seen: Vec<ViewerChanges>,
    pub(crate) effects: Vec<Effect>,
    /// Set when this round wrote the journal.
    pub commit: Option<store::Outcome>,
}

impl Output {
    /// Whether this round committed a checkpoint.
    pub fn has_checkpoint(&self) -> bool {
        (self.commit.as_ref()).is_some_and(|commit| commit.checkpoint_committed)
    }
}

/// Open a round on `world`, play its stages on `queue` with the PCs in `presence` present at
/// `last_round_at`, and pass the round, its time and the queue to `record_stage`. `Err` rolls the world
/// back to where the round opened, clock included. Either way the round closes.
pub(crate) fn play<T>(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    presence: &Presence,
    last_round_at: &str,
    queue: &[Intent],
    record_stage: impl FnOnce(&mut Round<'_>, Time, &[Intent]) -> Result<T, Reason>,
) -> Result<T, Reason> {
    world.open_round(defs.budget.max_state_keys_mutated);
    let savepoint = world.build_savepoint();
    let played = run_stages(defs, world, presence, last_round_at, queue)
        .and_then(|(mut round, time)| record_stage(&mut round, time, queue));
    if played.is_err() {
        world.rollback(savepoint);
    }
    world.accept();
    played
}

/// Run the stages before `record`, in order, on `world`, which has a round open on it. Returns
/// the round to record and its time.
fn run_stages<'r>(
    defs: &'r PackDefs,
    world: &'r mut ecs::Writer<'_, Save>,
    presence: &'r Presence,
    last_round_at: &str,
    queue: &[Intent],
) -> Result<(Round<'r>, Time), Reason> {
    let time = advance::run(defs, world, presence, last_round_at)?;
    let dice = Dice::new(world.seed.clone(), time.round_index);
    let mut round = Round {
        world: world.reborrow(),
        defs,
        presence,
        dice,
        ledger: Ledger::default(),
    };
    let candidates = pick::run(&mut round, queue)?;
    apply::run(&mut round, candidates, &time);
    end::run(&mut round, time.world_time_after)?;
    let (effects, refusals) = (&mut round.ledger.effects, &mut round.ledger.refusals);
    travel::open_conditional_paths(defs, &mut round.world, presence, effects, refusals);
    triggers::run(&mut round);
    travel::write_visits(defs, &mut round.world)?;
    Ok((round, time))
}
