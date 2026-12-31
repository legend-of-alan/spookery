//! Shared parts of the property tests: the runner config, a temporary pack, a world parsed
//! from save text, random legal verbs played against the pack, and verification.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::diagnostic;
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::{Presence, Save};
use crate::intent::Target;
use crate::rules::tiles::get_area_position;
use crate::rules::travel::list_visible_exits;
use crate::session;
use crate::storage::bundle;
use crate::storage::journal::line;
use crate::storage::save;
use crate::testing::{edit_save, DOCKS_LAST_ROUND_UNIX_SECS};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseError};

use crate::loader;
use crate::verification::rounds;

pub(crate) const CASES: u32 = 64;
pub(crate) const SEED: u64 = 0x0018_0018;

const VERBS: [&str; 8] = [
    "wait", "exert", "unequip", "travel", "take", "drop", "use", "equip",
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
    /// How many heartbeats run after the round, with Rowan present and nothing queued.
    pub heartbeats_after: u32,
}

/// What `commit_rounds` played.
pub(crate) struct PlaySummary {
    /// The rounds the journal holds.
    pub round_count: usize,
    pub empty_tick_count: usize,
    /// The save as it stood after the last round the journal holds.
    pub save_text: String,
}

pub(crate) struct TempPack(pub PathBuf);

impl Drop for TempPack {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Parse `save_text` into a world. Panics if the text is not a save.
pub(crate) fn parse_world(save_text: &str) -> ecs::World<Save> {
    ecs::World::new(save::parse(save_text).expect("the save reads"))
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
        (prop::collection::vec(pick_verb(), 0..=3), 0..=3u32).prop_map(
            |(verbs, heartbeats_after)| Plan {
                verbs,
                heartbeats_after,
            },
        ),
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

/// Queue the verbs the gate accepts, then run them and the heartbeats after them. The first round
/// and every other one after it run their verbs on a heartbeat with Rowan present, the rest with
/// nobody present. Habits are gathered with them. Closing the session at the end commits the rounds its last line still holds.
pub(crate) fn commit_rounds(pack: &Path, rounds: &[Plan]) -> Result<PlaySummary, String> {
    add_exert_success(pack)?;
    let lock = crate::lock::take(pack).map_err(|err| err.to_string())?;
    let mut session = crate::startup::resume(pack, lock).map_err(|err| err.to_string())?;
    let exert = VERBS
        .iter()
        .position(|verb| *verb == "exert")
        .expect("exert");
    let rowan_presence = Presence {
        players: 1,
        actors_present: vec!["rowan".into()],
    };
    let mut summary = PlaySummary {
        round_count: 0,
        empty_tick_count: 0,
        save_text: String::new(),
    };
    for (index, round) in rounds.iter().enumerate() {
        for plan in &round.verbs {
            queue_verb(&mut session, plan);
        }
        let pcs = session.list_pcs().count();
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
        let mut heartbeat_count = round.heartbeats_after;
        if index % 2 == 0 {
            heartbeat_count += 1;
        } else {
            session
                .commit_round(&Presence::default())
                .map_err(|err| format!("round {} refused to commit: {err}", index + 1))?;
            summary.round_count += 1;
            summary.save_text = save::emit(session.world()).map_err(|err| err.to_string())?;
        }
        for _ in 0..heartbeat_count {
            let output = session
                .run_round(&rowan_presence, DOCKS_LAST_ROUND_UNIX_SECS)
                .map_err(|err| format!("a heartbeat of round {}: {err}", index + 1))?;
            if output.is_some_and(|output| output.commit.is_some()) {
                summary.round_count += 1;
                summary.save_text = save::emit(session.world()).map_err(|err| err.to_string())?;
            } else {
                summary.empty_tick_count += 1;
            }
        }
    }
    match crate::startup::close(&mut session) {
        Ok(None) => Ok(summary),
        Ok(Some(divergence)) => Err(divergence.to_string()),
        Err(err) => Err(err.to_string()),
    }
}

/// Set how many rounds a journal line holds at most, `commit_every`, and how often a checkpoint
/// is taken, `checkpoint_every`, in the pack's `pack.yaml`. `commit_rounds` stamps the save after.
pub(crate) fn set_line_rounds(
    pack: &Path,
    commit_every: u64,
    checkpoint_every: u64,
) -> Result<(), String> {
    let path = pack.join("pack.yaml");
    let text = fs::read_to_string(&path).map_err(|err| err.to_string())?;
    let keys = format!("commit_every: {commit_every}\ncheckpoint_every: {checkpoint_every}\n");
    let text = format!("{}\n{keys}", text.trim_end());
    fs::write(&path, text).map_err(|err| err.to_string())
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
    edit_save(pack, |_| {});
    Ok(())
}

fn queue_verb(session: &mut session::Session, plan: &VerbPlan) {
    let pcs: Vec<ActorId> = session.list_pcs().cloned().collect();
    if pcs.is_empty() {
        return;
    }
    let actor = &pcs[plan.pc % pcs.len()];
    let verb = VERBS[plan.verb % VERBS.len()];
    let Some(target) = choose_target(session, actor, verb, plan.token) else {
        return;
    };
    let _ = session.queue_player_verb(
        &Presence::default(),
        actor,
        verb,
        target.target_text().as_deref(),
    );
}

fn choose_target(
    session: &session::Session,
    actor: &ActorId,
    verb: &str,
    token: usize,
) -> Option<Target> {
    match verb {
        "wait" | "exert" => Some(Target::Empty),
        "travel" => {
            let world = session.world();
            let (area_id, _) = get_area_position(world, actor)?;
            let nobody = Presence::default();
            let exits = list_visible_exits(session.defs(), world, &nobody, actor, area_id);
            if exits.is_empty() {
                return None;
            }
            Some(Target::Exit(exits[token % exits.len()].id.clone()))
        }
        "take" | "drop" | "use" | "equip" | "unequip" => {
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
    let reader = session.world().reader();
    let entity_id = entity::Id::Actor(actor.clone());
    let items = reader.get::<component::Item>(&entity_id);
    ids.extend(items.iter().map(|(id, _)| id.to_string()));
    if let Some((area_id, _)) = get_area_position(session.world(), actor) {
        let area_entity_id = entity::Id::Area(area_id.clone());
        let floor_items = reader.get::<component::FloorItem>(&area_entity_id);
        ids.extend(floor_items.iter().map(|(_, id, _)| id.to_string()));
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Put the rows of each line in the pack's journal in from the base, checking each save hash,
/// then play every round again from the base under the pack's defs through verification. Gives
/// back each round verification played, with what it showed, which must be all `round_count`
/// rounds played.
pub(crate) fn verify_every_round(
    pack: &Path,
    round_count: usize,
) -> Result<Vec<line::Round>, TestCaseError> {
    let fail = |detail: String| TestCaseError::fail(detail);
    let lines = bundle::read_lines(pack)
        .map_err(|error| fail(format!("{}: {}", error.file_path, error.detail)))?;
    let base = bundle::read_base(pack).map_err(|err| fail(err.to_string()))?;
    line::apply_journal(&lines, &base, None).map_err(|err| fail(err.to_string()))?;
    let base =
        save::parse_bytes(&base).map_err(|err| fail(diagnostic::find_reason(&err).to_string()))?;
    let defs = loader::run(pack).map_err(|err| fail(format!("{err:?}")))?;
    let mut played_rounds = Vec::new();
    let mut keep = |round: &line::Round| played_rounds.push(round.clone());
    rounds::run_with(&lines, base, Arc::new(defs), &mut keep)
        .map_err(|divergence| fail(divergence.to_string()))?;
    if played_rounds.len() != round_count {
        return Err(fail(format!(
            "played {round_count} rounds but verification played {} again",
            played_rounds.len()
        )));
    }
    Ok(played_rounds)
}
