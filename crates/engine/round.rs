//! Play one round, commit it, and play the idle rounds an absence earns.

pub(crate) mod dice;
pub(crate) mod ledger;
pub(crate) mod stages;
pub mod verification;

#[cfg(test)]
mod prop;

pub(crate) use dice::Dice;
pub(crate) use ledger::Ledger;
pub(crate) use stages::advance::Time;

use std::sync::Arc;

use crate::canon::budget::Budget;
use crate::canon::Canon;
use crate::ecs::{self, component, Presence};
use crate::intent::Intent;
use crate::rules::effect::Effect;
use crate::rules::roll;
use crate::rules::travel;
use crate::rules::visibility::{RecipientLine, ViewerChanges};
use crate::session;
use crate::store;
use crate::Reason;

use crate::round::stages::{advance, apply, end, pick, record, triggers};

/// A round under way, which its stages share. `run_stages` builds it.
pub(crate) struct Round<'r> {
    pub world: &'r mut ecs::World,
    pub canon: &'r Canon,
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

/// Play the rounds `real_hours` of absence earn, at an empty table. A short absence plays one.
pub(crate) fn run_idle(
    session: &mut session::Session,
    wall: &str,
    real_hours: u64,
) -> Result<(), Reason> {
    let rounds = if real_hours == 0 {
        1
    } else {
        count_idle(session.budget(), real_hours)?.max(1)
    };
    let empty = Presence::default();
    for _ in 0..rounds {
        run(session, &empty, wall, false)?;
    }
    Ok(())
}

/// How many rounds `real_hours` of empty-table absence earn, within the budget's caps.
fn count_idle(budget: &Budget, real_hours: u64) -> Result<u64, Reason> {
    let every = budget.round_every_real_seconds;
    let idle_ticks = budget.idle_ticks_per_round;
    if every == 0 || idle_ticks == 0 {
        return Err(Reason::Schema);
    }
    let absence_seconds = real_hours.checked_mul(3600).ok_or(Reason::OutOfRange)?;
    let printed = absence_seconds.div_ceil(every);
    let tick_cap = budget
        .idle_max_ticks_per_real_hour
        .checked_mul(real_hours)
        .ok_or(Reason::OutOfRange)?;
    let by_ticks = tick_cap / idle_ticks;
    Ok(printed.min(budget.idle_catchup_max_rounds).min(by_ticks))
}

/// Keep playing while a seated PC is still busy. The burst starts only when every
/// seated PC is busy. `already` counts a round this call did not play, and the burst
/// stops at `max_fastforward_rounds` including that round.
pub(crate) fn fast_forward(
    session: &mut session::Session,
    presence: &Presence,
    wall: &str,
    already: u32,
) -> Result<Vec<Output>, Reason> {
    let cap = session.budget().max_fastforward_rounds;
    let busy = list_busy(session, presence);
    if busy.is_empty() || busy.contains(&false) {
        return Ok(Vec::new());
    }
    let mut ran = already;
    let mut outputs = Vec::new();
    while u64::from(ran) < cap
        && list_busy(session, presence).contains(&true)
        && session.queued_intents().is_empty()
    {
        outputs.push(run(session, presence, wall, true)?);
        ran += 1;
    }
    Ok(outputs)
}

/// Whether each seated PC is busy at the current world time.
fn list_busy<Lock>(session: &session::Session<Lock>, presence: &Presence) -> Vec<bool> {
    let (world, actors) = (session.world(), session.world().actors());
    presence
        .actors_present
        .iter()
        .map(|id| actors.get::<component::Act>(id).is_busy(world.world_time))
        .collect()
}

/// Play the queue and commit the round. Only a session that owns the pack lock can. A failure
/// taking the write guard or writing the latest checkpoint leaves the world and the queue as
/// they were.
pub(crate) fn run(
    session: &mut session::Session,
    presence: &Presence,
    wall: &str,
    fast_forward: bool,
) -> Result<Output, Reason> {
    let canon = Arc::clone(session.world().canon());
    let root = session.root().to_path_buf();
    let write_guard = store::lock::take_write(&root, session.lock())?;
    store::write_latest_checkpoint(session, &write_guard)?;
    session.play_or_rollback(|world, queue| {
        let (mut round, time) = run_stages(&canon, world, presence, wall, queue)?;
        record::run(&mut round, &root, time, queue, fast_forward, &write_guard)
    })
}

/// Play the queue a journal line kept, in memory, with the seats it recorded.
pub(crate) fn replay(
    session: &mut session::Session<()>,
    wall: &str,
    queue: &[Intent],
    presence: &Presence,
) -> Result<Output, Reason> {
    let canon = Arc::clone(session.world().canon());
    session.play_or_rollback(|world, _| {
        let (mut round, _) = run_stages(&canon, world, presence, wall, queue)?;
        let output = record::take_output(&mut round);
        round.world.bump_state_rev()?;
        Ok(output)
    })
}

/// Every stage but `record`, in order, on `world`, which has a round open on it. Returns
/// the round to record and its time. The candidates' rules borrow the canon, not the world,
/// while the later stages write it.
fn run_stages<'r>(
    canon: &'r Canon,
    world: &'r mut ecs::World,
    presence: &'r Presence,
    wall: &str,
    queue: &[Intent],
) -> Result<(Round<'r>, Time), Reason> {
    let time = advance::run(canon, world, presence, wall)?;
    let dice = Dice::new(world.seed.clone(), time.round_index);
    let mut round = Round {
        world,
        canon,
        presence,
        dice,
        ledger: Ledger::default(),
    };
    let candidates = pick::run(&mut round, queue)?;
    apply::run(&mut round, candidates, &time);
    end::run(&mut round, time.world_time_after)?;
    travel::open_conditional_paths(canon, round.world, presence, &mut round.ledger);
    triggers::run(&mut round);
    travel::note_exits(canon, round.world)?;
    Ok((round, time))
}
