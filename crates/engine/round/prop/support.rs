//! Shared parts of the property tests: the runner config, a temporary pack, a world parsed
//! from save text, random legal verbs played against the pack, and the replay check.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::ecs::Presence;
use crate::ecs::{self, component};
use crate::intent::Target;
use crate::loader;
use crate::pack_defs::entity::ActorId;
use crate::pack_defs::PackDefs;
use crate::rules::travel::list_visible_exits;
use crate::session;
use crate::store::journal;
use crate::store::save;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseError};

use crate::replay;
use crate::round;

pub(crate) const CASES: u32 = 64;
pub(crate) const SEED: u64 = 0x0018_0018;

const VERBS: [&str; 8] = [
    "wait", "exert", "unwield", "travel", "take", "drop", "use", "wield",
];

#[derive(Clone, Debug)]
pub(crate) struct VerbPlan {
    pub pc: usize,
    pub verb: usize,
    pub token: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub verbs: Vec<VerbPlan>,
}

pub(crate) struct TempPack(pub PathBuf);

impl Drop for TempPack {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Parse `save_text` into a world against `defs`. Panics if the text is not a save.
pub(crate) fn parse_world(save_text: &str, defs: &Arc<PackDefs>) -> ecs::World {
    ecs::World::new(
        save::parse(save_text).expect("the save reads"),
        Arc::clone(defs),
    )
}

pub(crate) fn build_runner_config() -> Config {
    Config {
        cases: CASES,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(SEED),
        ..Config::default()
    }
}

pub(crate) fn arb_rounds() -> impl Strategy<Value = Vec<Plan>> {
    prop::collection::vec(
        prop::collection::vec(pick_verb(), 0..=3).prop_map(|verbs| Plan { verbs }),
        1..=5,
    )
}

fn pick_verb() -> impl Strategy<Value = VerbPlan> {
    (0..3usize, 0..VERBS.len(), 0..8usize).prop_map(|(pc, verb, token)| VerbPlan {
        pc,
        verb,
        token,
    })
}

/// Queue the verbs the gate accepts, then play the round. Habits are gathered with them.
pub(crate) fn play_rounds(pack: &Path, rounds: &[Plan]) -> Result<(), String> {
    add_exert_success(pack)?;
    let lock = crate::lock::take(pack).map_err(|err| err.to_string())?;
    let mut session = session::Session::resume(pack, lock).map_err(|err| err.to_string())?;
    let exert = VERBS
        .iter()
        .position(|verb| *verb == "exert")
        .expect("exert");
    for (index, round) in rounds.iter().enumerate() {
        for plan in &round.verbs {
            queue_verb(&mut session, plan);
        }
        let pcs = count_pcs(&session);
        for pc in 0..pcs {
            queue_verb(
                &mut session,
                &VerbPlan {
                    pc,
                    verb: exert,
                    token: 0,
                },
            );
        }
        let wall = session.world().last_round_at.clone();
        round::run(&mut session, &Presence::default(), &wall, false)
            .map_err(|err| format!("round {} refused to play: {err}", index + 1))?;
    }
    Ok(())
}

fn count_pcs(session: &session::Session) -> usize {
    session
        .world()
        .actors()
        .query::<&component::ControlType>()
        .iter()
        .filter(|control_type| matches!(control_type, component::ControlType::Pc))
        .count()
}

/// A successful `exert` attempt adds one lamp oil. The docks list is empty, so the
/// roll would not otherwise change the save.
fn add_exert_success(pack: &Path) -> Result<(), String> {
    let path = pack.join("rules/verbs.yaml");
    let text = fs::read_to_string(&path).map_err(|err| err.to_string())?;
    let needle = "      success_at: 0\n    do: []\n";
    let replacement = "      success_at: 0\n    do: []\n    success:\n      - item:\n          of: self\n          id: lamp_oil\n          add: 1\n";
    if !text.contains(needle) {
        return Err("the exert attempt was not where the property expected".to_string());
    }
    fs::write(&path, text.replacen(needle, replacement, 1)).map_err(|err| err.to_string())?;
    let rev = loader::hash(pack).map_err(|err| err.to_string())?;
    let save_path = pack.join(save::FILE);
    let save_text = fs::read_to_string(&save_path).map_err(|err| err.to_string())?;
    let mut save = save::parse(&save_text).map_err(|err| format!("{err:?}"))?;
    save.pack_rev = rev;
    fs::write(
        &save_path,
        save::emit(&save).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())
}

fn queue_verb(session: &mut session::Session, plan: &VerbPlan) {
    let pcs: Vec<ActorId> = session
        .world()
        .actors()
        .query::<(ActorId, &component::ControlType)>()
        .iter()
        .filter(|(_, control_type)| matches!(control_type, component::ControlType::Pc))
        .map(|(id, _)| id.clone())
        .collect();
    if pcs.is_empty() {
        return;
    }
    let actor = &pcs[plan.pc % pcs.len()];
    let verb = VERBS[plan.verb % VERBS.len()];
    let Some(target) = choose_target(session, actor, verb, plan.token) else {
        return;
    };
    let _ = session.queue_player_verb(&Presence::default(), actor, verb, target.token());
}

fn choose_target(
    session: &session::Session,
    actor: &ActorId,
    verb: &str,
    token: usize,
) -> Option<Target> {
    match verb {
        "wait" | "exert" | "unwield" => Some(Target::Empty),
        "travel" => {
            let exits = list_visible_exits(session.defs(), session.world(), actor);
            if exits.is_empty() {
                return None;
            }
            Some(Target::Path(
                exits[token % exits.len()].path_id.as_str().into(),
            ))
        }
        "take" | "drop" | "use" | "wield" => {
            let items = list_item_tokens(session, actor);
            if items.is_empty() {
                return None;
            }
            Some(Target::Item(items[token % items.len()].clone()))
        }
        _ => None,
    }
}

fn list_item_tokens(session: &session::Session, actor: &ActorId) -> Vec<String> {
    let mut ids: Vec<String> = session.defs().items.keys().cloned().collect();
    let world = session.world();
    if let Some(place) = world.actors().get::<component::Place>(actor).place_id() {
        let items = world.actors().get::<component::Item>(actor);
        ids.extend(items.iter().map(|(id, _)| id.to_string()));
        let lying = world.places().get::<component::Item>(place);
        ids.extend(lying.iter().map(|(id, _)| id.to_string()));
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Replay the journal and compare it with the state hash on the last record.
pub(crate) fn assert_replay_matches(pack: &Path) -> Result<(), TestCaseError> {
    let entries = journal::read_records(pack)
        .map_err(|error| TestCaseError::fail(format!("{}: {}", error.file, error.detail)))?;
    let report = replay::apply_journal(pack, &entries, None, None)
        .map_err(|err| TestCaseError::fail(err.to_string()))?;
    let Some(last) = entries.iter().rev().find(|entry| entry.changes_state()) else {
        return Err(TestCaseError::fail(
            "the rounds wrote no record".to_string(),
        ));
    };
    let replayed = crate::hash::compute_blake2s_tagged(&report.now_yaml);
    let recorded = crate::testing::journal::read_state_hash(last);
    if replayed == recorded {
        return Ok(());
    }
    Err(TestCaseError::fail(format!(
        "state hash differed: record {recorded} replayed {replayed}"
    )))
}
