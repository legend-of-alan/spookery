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

/// What one round showed. Returned from the engine's round to the host table, which sends it on
/// to players, the GM and the digest. `lines` and `seen` are empty when no human was seated.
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
    let write = store::lock::take_write(session.root(), session.lock())?;
    store::write_latest_checkpoint(session, &write)?;
    play_or_roll_back(session, |session| {
        let (world, queue) = session.world_and_queue_mut();
        let staged = run_stages(&canon, world, presence, wall, queue)?;
        record::run(session, staged, presence, wall, fast_forward, &write)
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
    play_or_roll_back(session, |session| {
        let world = session.world_mut();
        let mut ledger = run_stages(&canon, world, presence, wall, queue)?.ledger;
        let output = record::take_output(&canon, world, presence, &mut ledger);
        world.bump_state_rev()?;
        Ok(output)
    })
}

/// Open a round on the session's world and `play` it. `Ok` keeps the round and clears the queue.
/// `Err` rolls the world back to where the round opened, clock included, and keeps the queue.
/// Either way the round closes.
fn play_or_roll_back<Lock>(
    session: &mut session::Session<Lock>,
    play: impl FnOnce(&mut session::Session<Lock>) -> Result<Output, Reason>,
) -> Result<Output, Reason> {
    let world = session.world_mut();
    world.open_round();
    let point = world.savepoint();
    let played = play(session);
    let (world, queue) = session.world_and_queue_mut();
    match &played {
        Ok(_) => queue.clear(),
        Err(_) => world.rollback(point),
    }
    world.accept();
    played
}

/// Every stage but `record`, in order, on `world`, which has a round open on it. The candidates'
/// rules borrow the canon, not the save, while the later stages write it.
fn run_stages(
    canon: &Canon,
    world: &mut ecs::World,
    presence: &Presence,
    wall: &str,
    queue: &[Intent],
) -> Result<stages::Output, Reason> {
    let clock = advance::run(canon, world, presence, wall)?;
    let mut dice = Dice::new(world.seed.clone(), clock.round_index);
    let mut ledger = Ledger::default();
    let candidates = pick::run(canon, world, presence, queue, &mut ledger)?;
    apply::run(
        canon,
        world,
        presence,
        candidates,
        &clock,
        &mut dice,
        &mut ledger,
    );
    let until = clock.world_time_after;
    end::run(canon, world, presence, until, &mut dice, &mut ledger)?;
    travel::open_conditional_paths(canon, world, presence, &mut ledger);
    triggers::run(canon, world, presence, &mut dice, &mut ledger);
    travel::note_exits(canon, world)?;
    Ok(stages::Output { clock, ledger })
}
