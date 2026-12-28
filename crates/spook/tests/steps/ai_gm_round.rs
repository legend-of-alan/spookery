//! When the AI GM commits a round on its own: once every player who can act has queued, when
//! every PC is busy, when it connects and when a player leaves, and how the model narrates
//! that commit in a turn of its own.

use std::path::Path;

use cucumber::{given, then, when};
use serde_json::Value;

use crate::support::{self, copy_pack};
use crate::World;

use super::ai_gm_loop::{assert_one_round_plays, list_turn_observations, read_newest_commit};
use super::host::{self, wait};
use super::scripted_gm::start_ai_gm;
use super::travel::begin_timed_exit;

#[given(expr = "a docks session with Harbormouse and Rowan claimed")]
async fn a_docks_session_with_harbormouse_and_rowan(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-wait");
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    host::claim_actor(world, &pack, "rowan").await;
    world.pack = Some(pack);
}

/// Rowan's travel up the stairs takes 15 ticks, three rounds, and each commit plays one round.
#[given(
    expr = "a docks session with Rowan claimed on a three-round travel to Mira's rooms, one round per fast-forward"
)]
async fn a_docks_session_with_rowan_travelling(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-travel");
    limit_fast_forward_to_one_round(&pack);
    support::edit_save(&pack, |writer| {
        let until_ticks = writer.world_time + 15;
        begin_timed_exit(writer, "rowan", until_ticks, "docks_shop", "stairs");
    });
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

/// A travel costs 10 ticks, two rounds, and each commit plays one
/// round.
#[given(
    expr = "a docks session with Rowan claimed where a travel takes two rounds, one round per fast-forward"
)]
async fn a_docks_session_with_rowan_claimed_and_slow_travel(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-end-turn");
    support::set_travel_cost(&pack, "{ ticks: 10 }");
    limit_fast_forward_to_one_round(&pack);
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

/// Sets the pack's `max_fastforward_rounds` to 1 and matches the save to it.
fn limit_fast_forward_to_one_round(pack: &Path) {
    support::append(
        &pack.join("world/world.yaml"),
        "time:\n  max_fastforward_rounds: 1\n",
    );
    support::match_save_to_pack(pack);
}

#[given(expr = "a scripted model that queues Briar's wait and answers with no tool call")]
fn a_model_that_queues_briars_wait(world: &mut World) {
    world
        .model
        .push(&[("queue", r#"{"actor":"briar","verb":"wait"}"#)]);
}

#[when(expr = "{word} releases the claim")]
async fn a_player_releases_the_claim(world: &mut World, actor_name: String) {
    let defs = support::load_defs(host::find_pack(world));
    let actor_id = support::resolve_id(&defs, &actor_name);
    host::release_actor(world, &actor_id).await;
}

/// Rowan's player claims, says `text`, and the model's turn that shows it is read.
#[when(expr = "Rowan claims and says {string}")]
async fn rowan_claims_and_says(world: &mut World, text: String) {
    let pack = host::find_pack(world).to_path_buf();
    host::claim_rowan(world, &pack).await;
    host::send_actor_line(world, "rowan", &format!("say {text}"), "\"kind\":\"say\"").await;
    world.last_observation = super::ai_gm_loop::wait_observation_with(world, &text).await;
}

#[when(expr = "the AI GM connects")]
async fn the_ai_gm_connects(world: &mut World) {
    world.player_text_offset = host::read_player_text_offset(world);
    world.ai_gm = Some(start_ai_gm(world, world.model.clone()).await);
}

/// The first turn whose observation has the cause `commit`.
#[when(expr = "the commit starts a narration turn")]
async fn the_commit_starts_a_narration_turn(world: &mut World) {
    let observations = wait_commit_turn(world).await;
    let observation =
        (observations.into_iter()).find(|observation| observation["cause"] == "commit");
    world.last_observation = observation.expect("a turn caused by a commit");
}

/// Every turn's observation so far, read once a commit has started a turn.
async fn wait_commit_turn(world: &World) -> Vec<Value> {
    wait::until("a turn caused by a commit", async || {
        let observations = list_turn_observations(world);
        let has_commit = (observations.iter()).any(|observation| observation["cause"] == "commit");
        has_commit
            .then_some(observations.clone())
            .ok_or_else(|| format!("{observations:?}"))
    })
    .await
}

#[then(expr = "that observation's newest commit changes {string}")]
fn that_observation_changes(world: &mut World, key: String) {
    let observation = &world.last_observation;
    let changed_keys = read_newest_commit(observation)["changed_keys"].as_array();
    let has_key = changed_keys.is_some_and(|keys| keys.iter().any(|listed| *listed == key));
    assert!(has_key, "{observation}");
}

/// `actor_ids` are the ids `waiting_on` lists, joined by `, `.
#[then(expr = "the first observation waits on {string}")]
fn the_first_observation_waits_on(world: &mut World, actor_ids: String) {
    let observations = list_turn_observations(world);
    let first = observations.first().expect("a model call");
    assert_eq!(host::join_ids(&first["waiting_on"]), actor_ids, "{first}");
}

#[then(expr = "one round plays Harbormouse's, Briar's and Rowan's verbs together")]
async fn one_round_plays_three_verbs(world: &mut World) {
    assert_one_round_plays(world, &["harbormouse", "briar", "rowan"]).await;
}

/// `causes` are the causes of every turn so far, joined by `, `, read once a commit started one.
#[then(expr = "the model's turns were caused by {string}")]
async fn the_turns_were_caused_by(world: &mut World, causes: String) {
    let observations = wait_commit_turn(world).await;
    let turn_causes: Vec<&str> = (observations.iter())
        .filter_map(|observation| observation["cause"].as_str())
        .collect();
    assert_eq!(turn_causes.join(", "), causes, "{observations:?}");
}

#[then(expr = "no turn before that observation narrated a commit")]
fn no_turn_before_narrated_a_commit(world: &mut World) {
    let observations = list_turn_observations(world);
    let earlier_observations =
        (observations.iter()).take_while(|observation| **observation != world.last_observation);
    let causes: Vec<&Value> = earlier_observations
        .map(|observation| &observation["cause"])
        .collect();
    assert!(!causes.iter().any(|cause| *cause == "commit"), "{causes:?}");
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

#[then(expr = "Rowan arrives in Mira's rooms with no player input")]
async fn rowan_arrives_in_miras_rooms(world: &mut World) {
    let text = host::find_first_player(world).text().clone();
    let offset = world.player_text_offset;
    wait::until("an actor view of Mira's rooms", async || {
        let added = support::read_text(&text)
            .get(offset..)
            .unwrap_or_default()
            .to_string();
        let arrived = (added.lines()).any(|line| {
            serde_json::from_str::<Value>(line).is_ok_and(|message| {
                message["payload"]["kind"] == "actor_view"
                    && message["payload"]["area"]["area"] == "mira_rooms"
            })
        });
        arrived.then_some(()).ok_or(added)
    })
    .await;
}

/// Read once the commit turn that shows Rowan in Mira's rooms opened, so every commit of the
/// travel has had its turn.
#[then(expr = "the model narrated {int} commits, each in a turn of its own")]
async fn the_model_narrated_each_commit(world: &mut World, count: usize) {
    let observations = wait::until("a commit turn with Rowan in Mira's rooms", async || {
        let observations = list_commit_turn_observations(world);
        let shows_mira_rooms = (observations.iter()).any(|observation| {
            (observation["actors"].as_array().into_iter().flatten())
                .any(|actor| actor["id"] == "rowan" && actor["area"] == "mira_rooms")
        });
        shows_mira_rooms
            .then_some(observations.clone())
            .ok_or_else(|| format!("{observations:?}"))
    })
    .await;
    assert_eq!(observations.len(), count, "{observations:?}");
    for (index, observation) in observations.iter().enumerate() {
        let commits = observation["recent_commits"].as_array();
        assert_eq!(commits.map(Vec::len), Some(index + 1), "{observation}");
    }
}

/// `positions` are where each narration turn's `actors` put Rowan, joined by `, `.
#[then(expr = "those turns read Rowan at {string}")]
fn those_turns_read_rowan_at(world: &mut World, positions: String) {
    let observations = list_commit_turn_observations(world);
    let listed: Vec<&str> = (observations.iter())
        .flat_map(|observation| observation["actors"].as_array().into_iter().flatten())
        .filter(|actor| actor["id"] == "rowan")
        .filter_map(|actor| actor["area"].as_str())
        .collect();
    assert_eq!(listed.join(", "), positions, "{observations:?}");
}

/// The observation of each turn a commit caused, in turn order.
fn list_commit_turn_observations(world: &World) -> Vec<Value> {
    (list_turn_observations(world).into_iter())
        .filter(|observation| observation["cause"] == "commit")
        .collect()
}
