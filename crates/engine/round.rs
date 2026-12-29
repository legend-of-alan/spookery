//! The stages of one round, run in order on a world with a round open.

pub(crate) mod dice;
pub(crate) mod ledger;
pub(crate) mod stages;

#[cfg(test)]
mod prop;

use crate::game::ecs;
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::Intent;
use crate::rules::effect::Effect;
use crate::rules::roll;
use crate::rules::travel;
use crate::rules::view::visibility::{RecipientText, ViewerChanges};
use crate::storage::writer;
use crate::Reason;
use spookery_protocol::PlayerVerb;

use crate::round::stages::{advance, end, pick, start, triggers};

/// A round under way, which every stage after `advance` shares.
pub(crate) struct Round<'r> {
    pub world: ecs::Writer<'r, Save>,
    pub defs: &'r PackDefs,
    pub presence: &'r Presence,
    pub dice: dice::Dice,
    pub ledger: ledger::Ledger,
}

impl Round<'_> {
    /// Whether the round changed nothing but the clock and showed nothing. It reads the stores'
    /// histories, so call it before `accept`.
    pub(crate) fn is_empty(&mut self) -> bool {
        self.ledger.is_empty()
            && self.world.list_memories().next().is_none()
            && self.world.list_changed_row_keys().is_empty()
    }
}

/// What one round showed. Returned from the engine's round to the host, which sends it on
/// to players, the GM and the digest. `texts` and `seen` are empty when no player was present.
pub struct Output {
    pub reports: Vec<roll::Report>,
    /// The players' verbs the round ran, refused or ended, each once.
    pub player_verbs: Vec<PlayerVerb>,
    pub dice: Vec<String>,
    pub changed_keys: Vec<String>,
    pub texts: Vec<RecipientText>,
    pub seen: Vec<ViewerChanges>,
    pub(crate) effects: Vec<Effect>,
    /// Set when this round wrote the journal.
    pub commit: Option<writer::Output>,
}

impl Output {
    /// Whether this round committed a checkpoint.
    pub fn has_checkpoint(&self) -> bool {
        (self.commit.as_ref()).is_some_and(|commit| commit.checkpoint_committed)
    }
}

/// Open a round on `world`, run its stages on `queue` with the PCs in `presence` present at
/// `last_round_at`, and pass the round, its time and the queue to `record_stage`. `Err` rolls the world
/// back to where the round opened, clock included. Either way the round closes.
pub(crate) fn run<T>(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    presence: &Presence,
    last_round_at: &str,
    queue: &[Intent],
    record_stage: impl FnOnce(&mut Round<'_>, advance::Time, &[Intent]) -> Result<T, Reason>,
) -> Result<T, Reason> {
    world.open_round();
    let savepoint = world.build_savepoint();
    let result = run_stages(defs, world, presence, last_round_at, queue)
        .and_then(|(mut round, time)| record_stage(&mut round, time, queue));
    if result.is_err() {
        world.rollback(savepoint);
    }
    world.accept();
    result
}

/// Run the stages before `record`, in order, on `world`, which has a round open on it. Returns
/// the round to record and its time.
fn run_stages<'r>(
    defs: &'r PackDefs,
    world: &'r mut ecs::Writer<'_, Save>,
    presence: &'r Presence,
    last_round_at: &str,
    queue: &[Intent],
) -> Result<(Round<'r>, advance::Time), Reason> {
    let time = advance::run(defs, world, presence, last_round_at)?;
    let dice = dice::Dice::new(world.seed.clone(), time.round_index);
    let mut round = Round {
        world: world.reborrow(),
        defs,
        presence,
        dice,
        ledger: ledger::Ledger::default(),
    };
    for intent in queue {
        round.ledger.add_player_verb(intent);
    }
    let candidates = pick::run(&mut round, queue);
    start::run(&mut round, candidates, &time);
    end::run(&mut round, time.world_time_after)?;
    triggers::run(&mut round);
    travel::write_visits(defs, &mut round.world)?;
    Ok((round, time))
}
