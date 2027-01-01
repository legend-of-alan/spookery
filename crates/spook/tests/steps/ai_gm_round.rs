//! The turn a round starts: what the model reads of the round, and how the queued verbs reach
//! that round.

use cucumber::{given, then, when};
use serde_json::Value;
use spookery_engine::testing::replay_world;

use crate::support::{self, copy_pack};
use crate::World;

use super::ai_gm_loop::{list_turn_observations, read_newest_round};
use super::host;
use super::scripted_gm::find_ai_gm;

#[given(expr = "a docks session with Harbormouse and Rowan claimed")]
async fn a_docks_session_with_harbormouse_and_rowan(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-wait");
    host::serve_in_process(world, &pack).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    host::claim_actor(world, &pack, "rowan").await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with Rowan claimed where a travel takes two rounds")]
async fn a_docks_session_where_a_travel_takes_two_rounds(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-travel");
    support::set_travel_cost(&pack, "{ ticks: 2 }");
    support::match_save_to_pack(&pack);
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "a scripted model that queues Briar's wait and answers with no tool call")]
fn a_model_that_queues_briars_wait(world: &mut World) {
    world
        .model
        .push(&[("queue", r#"{"actor":"briar","verb":"wait"}"#)]);
}

/// Waits for the turn that narrates the newest round.
#[when(expr = "the round starts a narration turn")]
async fn the_round_starts_a_narration_turn(world: &mut World) {
    let world_time_ticks = replay_world(host::find_pack(world)).world_time;
    let gm = find_ai_gm(world);
    let observation = gm
        .advance_until("a turn caused by the newest round", async || {
            let observations = list_turn_observations(world);
            let narrates_newest = |observation: &&Value| {
                observation["cause"] == "round" && observation["world_time"] == world_time_ticks
            };
            let observation = observations.iter().find(narrates_newest).cloned();
            observation.ok_or_else(|| format!("{observations:?}"))
        })
        .await;
    world.last_observation = observation;
}

#[then(expr = "that observation's newest round changes {string}")]
fn that_observation_changes(world: &mut World, key: String) {
    let observation = &world.last_observation;
    let changed_keys = read_newest_round(observation)["changed_keys"].as_array();
    let has_key = changed_keys.is_some_and(|keys| keys.iter().any(|listed| *listed == key));
    assert!(has_key, "{observation}");
}

/// `causes` are the causes of every turn so far, joined by `, `.
#[then(expr = "the model's turns were caused by {string}")]
fn the_turns_were_caused_by(world: &mut World, causes: String) {
    let observations = list_turn_observations(world);
    let turn_causes: Vec<&str> = (observations.iter())
        .filter_map(|observation| observation["cause"].as_str())
        .collect();
    assert_eq!(turn_causes.join(", "), causes, "{observations:?}");
}

/// `queued` lists each queued verb as `actor verb`, then ` target` when it has one, joined by
/// `, `.
#[then(expr = "that observation's queued verbs hold {string}")]
fn that_observation_holds_queued_verbs(world: &mut World, queued: String) {
    let observation = &world.last_observation;
    let queued_verbs = observation["queued_verbs"]
        .as_array()
        .expect("queued_verbs");
    let listed_verbs: Vec<String> = (queued_verbs.iter())
        .map(|queued_verb| {
            let keys = ["actor", "verb", "target"];
            let values: Vec<&str> = keys
                .iter()
                .filter_map(|key| queued_verb[key].as_str())
                .collect();
            values.join(" ")
        })
        .collect();
    assert_eq!(listed_verbs.join(", "), queued, "{observation}");
}

#[then(expr = "that observation's newest round is {word} to the model")]
fn that_observations_newest_round_is(world: &mut World, newness: String) {
    let round = read_newest_round(&world.last_observation);
    assert_eq!(round["is_new"] == true, newness == "new", "{round}");
}

/// `verbs` lists the round's player verbs as `actor verb`, joined by `, `.
#[then(regex = r#"^that observation's (newest|oldest) round ran the player verbs "([^"]*)"$"#)]
fn that_observations_round_ran(world: &mut World, age: String, verbs: String) {
    let observation = &world.last_observation;
    let round = match age.as_str() {
        "newest" => read_newest_round(observation),
        _ => &observation["recent_rounds"][0],
    };
    let listed: Vec<String> = (round["player_verbs"].as_array().into_iter().flatten())
        .map(|ran| format!("{} {}", ran["actor"], ran["verb"]).replace('"', ""))
        .collect();
    assert_eq!(listed.join(", "), verbs, "{observation}");
}

#[then(expr = "that observation puts {word} in {word}")]
fn that_observation_puts_actor_in(world: &mut World, actor_id: String, area_id: String) {
    let observation = &world.last_observation;
    let is_there = (observation["actors"].as_array().into_iter().flatten())
        .any(|actor| actor["id"] == actor_id && actor["area"] == area_id);
    assert!(is_there, "{observation}");
}
