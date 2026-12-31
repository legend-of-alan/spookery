//! The stages of one round, run in order on a world with a round open.

pub(crate) mod dice;
pub(crate) mod ledger;
pub(crate) mod stages;

#[cfg(test)]
mod prop;

use crate::game::change::Report;
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity;
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::Intent;
use crate::rules::effect::{self, Effect};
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
    /// The notable entries of the ledger that habits the engine ran wrote, with the change rules
    /// they fired.
    pub habit_notable_entry_count: usize,
    /// Whether a modifier ended when time advanced, which no action's entries count.
    pub has_ended_modifier: bool,
}

impl Round<'_> {
    /// Whether habits the engine ran, with the change rules they fired, did all that is notable in
    /// the round, and did something. Call it before the ledger's reports are taken.
    fn is_engine_habits_only(&self) -> bool {
        !self.has_ended_modifier
            && self.habit_notable_entry_count > 0
            && self.habit_notable_entry_count == self.count_notable_entries()
    }

    /// How many of the ledger's entries give the GM something to narrate: changes that are not
    /// quiet, dice, reports and texts shown to a PC that is present.
    pub(crate) fn count_notable_entries(&self) -> usize {
        let ledger = &self.ledger;
        let notable_changes = (ledger.changes.iter())
            .filter(|change| !spookery_protocol::is_quiet_change(change.key.component_id));
        let actors_present = &self.presence.actors_present;
        let shown_texts = (ledger.effects.iter()).filter(|effect| match &effect.kind {
            effect::Kind::Show { to_ids, .. } => {
                to_ids.iter().any(|id| actors_present.contains(id))
            }
            _ => false,
        });
        notable_changes.count() + shown_texts.count() + ledger.dice.len() + ledger.reports.len()
    }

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
    /// Whether everything notable in the round came of habits the engine ran and the change rules
    /// they fired, and there was something notable.
    pub is_engine_habits_only: bool,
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
    apply_holds(world, queue, time.world_time_before)?;
    let has_ended_modifier =
        (world.reports().iter()).any(|report| matches!(report, Report::Modifier(..)));
    let mut round = Round {
        world: world.reborrow(),
        defs,
        presence,
        dice,
        ledger: ledger::Ledger::default(),
        habit_notable_entry_count: 0,
        has_ended_modifier,
    };
    for intent in queue {
        round.ledger.add_player_verb(intent);
    }
    let candidates = pick::run(&mut round, queue, &time);
    start::run(&mut round, candidates, &time);
    end::run(&mut round, time.world_time_after)?;
    triggers::run(&mut round);
    travel::write_visits(defs, &mut round.world)?;
    Ok((round, time))
}

/// Hold or release each actor the GM's intents in `queue` name with `hold_ticks`, in queue order,
/// counting from `world_time_before`.
fn apply_holds(
    world: &mut ecs::Writer<'_, Save>,
    queue: &[Intent],
    world_time_before: u64,
) -> Result<(), Reason> {
    for intent in queue {
        let (Some(actor_id), Some(hold_ticks)) = (&intent.actor_id, intent.args.hold_ticks) else {
            continue;
        };
        let held_until_ticks =
            (hold_ticks > 0).then(|| world_time_before.saturating_add(hold_ticks));
        let entity_id = entity::Id::Actor(actor_id.clone());
        (world.get_mut::<component::Act>(&entity_id)).set_held_until(held_until_ticks)?;
    }
    Ok(())
}
