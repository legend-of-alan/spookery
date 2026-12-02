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

use crate::ecs;
use crate::entity;
use crate::game::{component, Presence, Save};
use crate::intent::Intent;
use crate::pack_defs::budget::Budget;
use crate::pack_defs::PackDefs;
use crate::rules::effect::Effect;
use crate::rules::roll;
use crate::rules::travel;
use crate::rules::visibility::{RecipientLine, ViewerChanges};
use crate::session;
use crate::store;
use crate::Reason;

use crate::round::stages::{advance, apply, end, pick, record, triggers};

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

/// Play the rounds `real_hours` of absence earn, with no player present. A short absence plays one.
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

/// How many rounds `real_hours` with no player present earn, within the budget's caps.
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

/// Keep playing while a present PC is still busy. It starts only when every
/// present PC is busy, and stops at `max_fastforward_rounds`, counting the `rounds_played`
/// before this call. A round that fails is rolled back and ends the fast-forward. The rounds
/// before it stay committed.
pub(crate) fn fast_forward(
    session: &mut session::Session,
    presence: &Presence,
    wall: &str,
    mut rounds_played: u32,
) -> Vec<Output> {
    let cap = session.budget().max_fastforward_rounds;
    let busy = list_busy_states(session, presence);
    if busy.is_empty() || busy.contains(&false) {
        return Vec::new();
    }
    let mut outputs = Vec::new();
    while u64::from(rounds_played) < cap
        && list_busy_states(session, presence).contains(&true)
        && session.queued_intents().is_empty()
    {
        match run(session, presence, wall, true) {
            Ok(output) => outputs.push(output),
            Err(reason) => {
                let round_index = session.world().round_index + 1;
                tracing::warn!(code = %reason, round_index, "fast-forward stopped at a failed round");
                break;
            }
        }
        rounds_played += 1;
    }
    outputs
}

/// Whether each present PC is busy at the current world time.
fn list_busy_states<Lock>(session: &session::Session<Lock>, presence: &Presence) -> Vec<bool> {
    let world = session.world();
    presence
        .actors_present
        .iter()
        .map(|id| {
            let entity_id = entity::Id::Actor(id.clone());
            (world.reader().get::<component::Act>(&entity_id)).is_busy(world.world_time)
        })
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
    let root = session.root().to_path_buf();
    let write_guard = store::lock::take_write(&root, session.lock())?;
    store::write_latest_checkpoint(&root, session.world(), &write_guard)?;
    session.play_or_rollback(|defs, world, queue| {
        let (mut round, time) = run_stages(defs, world, presence, wall, queue)?;
        record::run(&mut round, &root, time, queue, fast_forward, &write_guard)
    })
}

/// Play the queue a journal line kept, in memory, with the presence it recorded.
pub(crate) fn replay(
    session: &mut session::Session<()>,
    wall: &str,
    queue: &[Intent],
    presence: &Presence,
) -> Result<Output, Reason> {
    session.play_or_rollback(|defs, world, _| {
        let (mut round, _) = run_stages(defs, world, presence, wall, queue)?;
        let output = record::take_output(&mut round);
        round.world.bump_state_rev()?;
        Ok(output)
    })
}

/// Run the stages before `record`, in order, on `world`, which has a round open on it. Returns
/// the round to record and its time.
fn run_stages<'r>(
    defs: &'r PackDefs,
    world: &'r mut ecs::Writer<'_, Save>,
    presence: &'r Presence,
    wall: &str,
    queue: &[Intent],
) -> Result<(Round<'r>, Time), Reason> {
    let time = advance::run(defs, world, presence, wall)?;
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

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::store::durability;
    use crate::testing;
    use crate::Presence;

    #[test]
    fn a_failed_fast_forward_round_keeps_the_committed_round_and_the_travel_ends_later() {
        let root = testing::copy_pack("docks", "fast-forward-fail");
        let _clear = durability::injected_fault::Guard;
        let map_path = root.join("world/map.yaml");
        let original = fs::read_to_string(&map_path).unwrap();
        let edited = original.replace(
            "  - path: docks_shop <-> docks_street\n",
            "  - path: docks_shop <-> docks_street\n    cost:\n      ticks: 10\n",
        );
        assert_ne!(edited, original, "docks_shop <-> docks_street moved");
        fs::write(&map_path, edited).unwrap();
        testing::append(&root.join("pack.yaml"), "checkpoint_every: 1\n");
        testing::match_save_to_pack(&root);
        let presence = Presence {
            players: 1,
            actors_present: vec!["rowan".into()],
        };
        let mut session = testing::resume(&root);
        let wall = session.world().last_round_at.clone();
        session
            .queue_player_verb(&presence, &"rowan".into(), "travel", Some("docks_street"))
            .unwrap();

        durability::injected_fault::arm("bundle-0001.jsonl");
        let outputs = session.commit_then_fast_forward(&presence, &wall).unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(session.world().round_index, 1);
        assert!(testing::is_busy(session.world(), "rowan"));
        assert_eq!(
            testing::read_position_text(session.world(), "rowan"),
            "path:docks_shop.docks_street"
        );

        let outputs = session.commit_then_fast_forward(&presence, &wall).unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(session.world().round_index, 2);
        assert!(!testing::is_busy(session.world(), "rowan"));
        assert_eq!(
            testing::read_position_text(session.world(), "rowan"),
            "docks_street"
        );
        drop(session);
        crate::round::verification::run(&root, None).unwrap();
        let _ = fs::remove_dir_all(&root);
    }
}
