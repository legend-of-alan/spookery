//! The AI GM's turn loop against a real host: perceive first, carry the pack's gm_brief,
//! recover from a refusal, queue several NPCs, stop at the model call limit, outwait the
//! graph's task timeout, and read each commit once.

use spookery_engine::{component, entity};
use std::fs;
use std::path::Path;
use std::time::Duration;

use cucumber::{given, then, when};
use serde_json::Value;
use spookery::agent::model;
use spookery_engine::testing::{read_act, replay_world};

use crate::support::{self, copy_pack};
use crate::World;

use super::host::{self, wait};
use super::scripted_gm::{read_tool_results, start_ai_gm};

/// graph-flow's default task timeout, which the turn graph keeps.
const GRAPH_TASK_TIMEOUT: Duration = Duration::from_secs(300);

const END_TURN: (&str, &str) = ("end_turn", "{}");
const QUEUE_MIRA_WAIT: (&str, &str) = ("queue", r#"{"actor":"mira","verb":"wait"}"#);
pub(super) const QUEUE_BRIAR_STRIKE: (&str, &str) = (
    "queue",
    r#"{"actor":"briar","verb":"strike","target":"harbormouse"}"#,
);
const NARRATION: &str = "The street opens past the shop door.";

#[given(expr = "a docks session with a claimed PC and the NPC Mira in the shop")]
#[given(expr = "a docks session with a claimed PC and the NPCs Mira and Aldric in the shop")]
async fn a_docks_session_with_npcs_in_the_shop(world: &mut World) {
    start_docks_session_with_mira(world, |_| {}).await;
}

#[given(
    expr = "a docks session with a claimed PC, the NPC Mira in the shop, and a shown and a hidden meter on the shop and on the world"
)]
async fn a_docks_session_with_mira_and_place_and_world_meters(world: &mut World) {
    start_docks_session_with_mira(world, write_shop_and_world_meters).await;
}

#[given(
    expr = "a docks session with a claimed PC, the NPC Mira in the shop, and gm_brief {string}"
)]
async fn a_docks_session_with_mira_and_gm_brief(world: &mut World, brief: String) {
    start_docks_session_with_mira(world, |pack| host::append_gm_brief(pack, &brief)).await;
}

#[given(
    expr = "a docks session with a claimed PC, the NPC Mira in the shop, the shop's gm_notes {string} and the loft's of {int} characters"
)]
async fn a_docks_session_with_mira_and_shop_and_loft_gm_notes(
    world: &mut World,
    shop_notes: String,
    loft_notes_chars: usize,
) {
    start_docks_session_with_mira(world, |pack| {
        add_place_gm_notes(pack, "docks_shop", &shop_notes);
        add_place_gm_notes(pack, "loft", &"n".repeat(loft_notes_chars));
        crate::support::match_save_to_pack(pack);
    })
    .await;
}

/// Gives the place `place_id` the `gm_notes` `notes` in its frontmatter.
fn add_place_gm_notes(pack: &Path, place_id: &str, notes: &str) {
    let place_page_path = pack.join(format!("world/places/{place_id}.md"));
    let frontmatter_end = "\n---\n";
    let notes_and_end = format!("\ngm_notes: {notes}{frontmatter_end}");
    super::pack_copy::replace_in_file(&place_page_path, frontmatter_end, &notes_and_end);
}

/// Shows the shop's `comfort` at 2 and a world meter `omen` at 1, and gives the shop `damp` and
/// the world `doom`, which stay hidden.
fn write_shop_and_world_meters(pack: &Path) {
    let build_meter_yaml = |id: &str, extra_line: &str| {
        format!("  - id: {id}\n    min: 0\n    base_cap: 5\n    max: 5\n    base: 1\n{extra_line}")
    };
    let shown_line = "    hidden: false\n";
    let world_meters_yaml = [
        build_meter_yaml("omen", shown_line),
        build_meter_yaml("doom", ""),
    ]
    .concat();
    let world_meters = format!("schema: meters\nmeters:\n{world_meters_yaml}");
    fs::write(pack.join("world/meters.yaml"), world_meters).unwrap();
    let shop_page_path = pack.join("world/places/docks_shop.md");
    let shop_page = fs::read_to_string(&shop_page_path).unwrap();
    let max_line = "    max: 3\n";
    assert!(shop_page.contains(max_line), "{shop_page}");
    let shop_meters_yaml = format!("{max_line}{shown_line}{}", build_meter_yaml("damp", ""));
    fs::write(
        shop_page_path,
        shop_page.replace(max_line, &shop_meters_yaml),
    )
    .unwrap();
    support::match_save_to_pack(pack);
}

/// Copies the docks pack, has `edit_pack` change its files, moves Mira to the shop, and claims a
/// PC. The files have to be on disk before the host starts.
async fn start_docks_session_with_mira(world: &mut World, edit_pack: impl FnOnce(&Path)) {
    let pack = copy_pack("docks", "ai-gm-loop");
    edit_pack(&pack);
    crate::support::edit_save(&pack, |now| {
        now.get_mut::<component::Position>(&entity::Id::Actor("mira".into()))
            .set("docks_shop")
            .unwrap();
    });
    let ecs_world = replay_world(&pack);
    for npc in ["mira", "aldric"] {
        let npc = entity::Id::Actor(npc.into());
        let place = ecs_world
            .reader()
            .get::<component::Position>(&npc)
            .place_id();
        assert_eq!(
            place.map(|place| place.as_str()),
            Some("docks_shop"),
            "{npc}"
        );
    }
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with Harbormouse claimed beside Briar")]
async fn a_docks_session_with_harbormouse_beside_briar(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-commit");
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with a claimed PC who has queued a verb")]
async fn a_docks_session_with_a_queued_verb(world: &mut World) {
    let (pack, _) = super::ai_gm::queue_travel(world, "ai-gm-stuck").await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with a claimed PC and the AI GM connected")]
async fn a_docks_session_with_a_claimed_pc_and_the_ai_gm(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-quiet");
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
    start_ai_gm_once(world).await;
}

#[given(
    expr = "a scripted model that perceives as Mira, then has Mira say hello, then ends the turn"
)]
fn a_model_that_perceives_first(world: &mut World) {
    world
        .model
        .push(&[("perceive", r#"{"scope":{"actor":"mira"}}"#)]);
    world.model.push(&[(
        "say",
        r#"{"to":{"place":"docks_shop"},"text":"hello","as":"mira"}"#,
    )]);
    world.model.push(&[END_TURN]);
}

#[given(expr = "a scripted model that perceives as Mira and as Rowan, then ends the turn")]
fn a_model_that_perceives_mira_and_rowan(world: &mut World) {
    world.model.push(&[
        ("perceive", r#"{"scope":{"actor":"mira"}}"#),
        ("perceive", r#"{"scope":{"actor":"rowan"}}"#),
    ]);
    world.model.push(&[END_TURN]);
}

#[given(expr = "a scripted model that perceives the shop and the world, then ends the turn")]
fn a_model_that_perceives_the_shop_and_the_world(world: &mut World) {
    world.model.push(&[
        ("perceive", r#"{"scope":{"place":"docks_shop"}}"#),
        ("perceive", r#"{"scope":"world"}"#),
    ]);
    world.model.push(&[END_TURN]);
}

#[given(
    expr = "a scripted model that perceives the shop, the street, the loft and as Mira, then ends the turn"
)]
fn a_model_that_perceives_three_places_and_mira(world: &mut World) {
    world.model.push(&[
        ("perceive", r#"{"scope":{"place":"docks_shop"}}"#),
        ("perceive", r#"{"scope":{"place":"docks_street"}}"#),
        ("perceive", r#"{"scope":{"place":"loft"}}"#),
        ("perceive", r#"{"scope":{"actor":"mira"}}"#),
    ]);
    world.model.push(&[END_TURN]);
}

#[given(expr = "a scripted model that queues a verb Mira can't play")]
fn a_model_that_queues_a_bad_verb(world: &mut World) {
    world
        .model
        .push(&[("queue", r#"{"actor":"mira","verb":"fly"}"#)]);
    world.model.push(&[QUEUE_MIRA_WAIT]);
    world.model.push(&[END_TURN]);
}

#[given(
    expr = "a scripted model that queues a verb for Mira and a verb for Aldric, then ends the turn"
)]
fn a_model_that_queues_two_npcs(world: &mut World) {
    world.model.push(&[
        QUEUE_MIRA_WAIT,
        ("queue", r#"{"actor":"aldric","verb":"wait"}"#),
    ]);
    world.model.push(&[END_TURN]);
    let say = format!(r#"{{"to":"session","text":"{NARRATION}"}}"#);
    world.model.push(&[("say", &say)]);
}

#[given(
    expr = "a scripted model that queues Briar's strike on Harbormouse and answers with no tool call"
)]
fn a_model_that_queues_a_strike_and_stops(world: &mut World) {
    world.model.push(&[QUEUE_BRIAR_STRIKE]);
}

/// Each strike rolls a d20, so the rolls tell the commits apart.
#[given(
    expr = "a scripted model that queues Briar's strike on Harbormouse and commits, {int} times in one turn"
)]
fn a_model_that_strikes_and_commits(world: &mut World, count: usize) {
    world
        .model
        .push(&[QUEUE_BRIAR_STRIKE, END_TURN].repeat(count));
}

#[given(expr = "a scripted model that ends the turn")]
fn a_model_that_ends_the_turn(world: &mut World) {
    world.model.push(&[END_TURN]);
}

#[given(expr = "a scripted model that only ever calls perceive")]
fn a_model_that_only_perceives(world: &mut World) {
    world
        .model
        .repeat(&[("perceive", r#"{"scope":{"actor":"rowan"}}"#)]);
}

/// Starts the AI GM with the scenario's model, unless it already runs.
async fn start_ai_gm_once(world: &mut World) {
    if world.ai_gm.is_none() {
        world.ai_gm = Some(start_ai_gm(world, world.model.clone()).await);
    }
}

#[when(expr = "the player says {string} to the AI GM")]
async fn the_player_says(world: &mut World, text: String) {
    say_as_player(world, &text).await;
}

/// The player's "say" starts the turn whose queue the host refuses.
#[when(expr = "the host refuses the queue")]
async fn the_host_refuses_the_queue(world: &mut World) {
    say_as_player(world, "evening").await;
}

/// Starts the AI GM, has the player say `text`, and waits until the turn it started is done.
pub(super) async fn say_as_player(world: &mut World, text: &str) {
    start_ai_gm_once(world).await;
    world.player_text_offset = host::read_player_text_offset(world);
    host::send_player_line(world, &format!("say {text}"), "\"kind\":\"say\"").await;
    world.model.wait_past_script().await;
}

#[when(expr = "the player queues travel")]
async fn the_player_queues_travel(world: &mut World) {
    let actor_id = host::find_first_player(world).actor_id.clone();
    queue_as_player(world, &actor_id, "travel docks_street").await;
}

#[when(expr = "the player queues {string} for the AI GM")]
async fn the_player_queues_for_the_ai_gm(world: &mut World, line: String) {
    let actor_id = host::find_first_player(world).actor_id.clone();
    queue_as_player(world, &actor_id, &line).await;
}

#[when(expr = "{word} queues {string} for the AI GM")]
async fn a_player_queues_for_the_ai_gm(world: &mut World, actor_name: String, line: String) {
    let defs = support::load_defs(host::find_pack(world));
    let actor_id = support::resolve_id(&defs, &actor_name);
    queue_as_player(world, &actor_id, &line).await;
}

/// Starts the AI GM, has `actor_id`'s player queue `line`, waits until the model was called
/// past its script, and reads the last turn's observation. The first player's text offset is
/// kept from the first queue on.
async fn queue_as_player(world: &mut World, actor_id: &str, line: &str) {
    if world.ai_gm.is_none() {
        world.player_text_offset = host::read_player_text_offset(world);
    }
    start_ai_gm_once(world).await;
    host::send_actor_line(world, actor_id, line, "\"kind\":\"queued\"").await;
    world.model.wait_past_script().await;
    world.last_observation = (list_turn_observations(world).pop()).expect("a turn observation");
}

/// The player says `text`, and the model's call that shows it is read.
#[when(expr = "the player then says {string}")]
async fn the_player_then_says(world: &mut World, text: String) {
    host::send_player_line(world, &format!("say {text}"), "\"kind\":\"say\"").await;
    world.last_observation = wait_observation_with(world, &text).await;
}

#[when(expr = "the GM's turn runs")]
async fn the_gms_turn_runs(world: &mut World) {
    world.player_text_offset = host::read_player_text_offset(world);
    start_ai_gm_once(world).await;
    host::wait_rounds_to_view(world, world.player_text_offset).await;
}

#[when(expr = "the session stays quiet for longer than the graph's task timeout")]
async fn the_session_stays_quiet(world: &mut World) {
    let gm = world.ai_gm.as_ref().expect("the AI GM runs");
    gm.advance(GRAPH_TASK_TIMEOUT + Duration::from_secs(1))
        .await;
}

/// The tool results the model's last call carried, in order, each beside its tool's id.
pub(super) fn read_last_results(world: &World) -> Vec<(String, String)> {
    let calls = world.model.calls();
    read_tool_results(calls.last().expect("a model call"))
}

#[then(expr = "the end_turn result shows {string} to {string}")]
fn the_end_turn_result_shows(world: &mut World, text: String, recipient_id: String) {
    let results = read_last_results(world);
    let committed = results
        .iter()
        .filter_map(|(_, result)| serde_json::from_str::<Value>(result).ok())
        .find(|result| result["kind"] == "committed")
        .unwrap_or_else(|| panic!("no end_turn result\n{results:?}"));
    let show_effects = serde_json::json!([{ "text": text, "recipients": [recipient_id] }]);
    assert_eq!(committed["show_effects"], show_effects, "{committed}");
}

/// The observation each turn opened with, in turn order: the observation of the first call of
/// each turn.
pub(super) fn list_turn_observations(world: &World) -> Vec<Value> {
    let calls = world.model.calls();
    let parse_turn_observation = |call: &Vec<model::Message>| {
        let is_follow_up_call = call
            .iter()
            .any(|message| matches!(message, model::Message::Assistant { .. }));
        (!is_follow_up_call).then(|| {
            call.iter().find_map(|message| match message {
                model::Message::User { content } => serde_json::from_str::<Value>(content).ok(),
                _ => None,
            })
        })?
    };
    calls.iter().filter_map(parse_turn_observation).collect()
}

/// The last entry of the observation's `recent_commits`.
pub(super) fn read_newest_commit(observation: &Value) -> &Value {
    let recent_commits = observation["recent_commits"].as_array();
    (recent_commits.and_then(|commits| commits.last())).unwrap_or_else(|| panic!("{observation}"))
}

#[then(expr = "that observation's newest commit refuses {string}")]
fn that_observation_refuses(world: &mut World, refused: String) {
    let observation = &world.last_observation;
    let listed = super::round_output::list_refused_verbs(read_newest_commit(observation));
    assert_eq!(listed, refused, "{observation}");
}

/// The observation of the first turn whose new player lines hold `text`.
pub(super) async fn wait_observation_with(world: &World, text: &str) -> Value {
    wait::until(&format!("a model call that shows {text}"), async || {
        let observations = list_turn_observations(world);
        let shows_text = |observation: &&Value| {
            let lines = observation["new_player_lines"].as_array();
            lines.is_some_and(|lines| lines.iter().any(|line| line["text"] == text))
        };
        (observations.iter().find(shows_text).cloned()).ok_or_else(|| format!("{observations:?}"))
    })
    .await
}

#[then(expr = "every model call carries the pack's gm_brief {string}")]
fn every_model_call_carries_the_pack_gm_brief(world: &mut World, brief: String) {
    let calls = world.model.calls();
    assert!(!calls.is_empty(), "{calls:?}");
    for messages in &calls {
        let shown = messages.iter().any(
            |message| matches!(message, model::Message::System { content } if content.contains(&brief)),
        );
        assert!(shown, "{calls:?}");
    }
}

#[then(expr = "the host saw a perceive as Mira before any say")]
fn a_perceive_came_before_any_say(world: &mut World) {
    let results = read_last_results(world);
    let first = |needle: &str| (results.iter()).position(|(_, result)| result.contains(needle));
    let view = first("\"viewer\":\"mira\"").unwrap_or_else(|| panic!("{results:?}"));
    let say = first("\"kind\":\"say\"").unwrap_or_else(|| panic!("{results:?}"));
    assert!(view < say, "{results:?}");
}

/// The perceive result the model read for `viewer`, on its last call.
pub(super) fn read_perceive_result(world: &World, viewer: &str) -> Value {
    find_perceive_result(world, |result| result["viewer"] == viewer)
}

/// The first perceive result of the model's last call that `is_wanted` picks.
pub(super) fn find_perceive_result(world: &World, is_wanted: impl Fn(&Value) -> bool) -> Value {
    let results = read_last_results(world);
    results
        .iter()
        .filter(|(tool_id, _)| tool_id == "perceive")
        .filter_map(|(_, result)| serde_json::from_str::<Value>(result).ok())
        .find(is_wanted)
        .unwrap_or_else(|| panic!("no such perceive result\n{results:?}"))
}

/// The shop's prose and the prose of each actor in it, and none for Bram in the street.
pub(super) fn assert_shop_prose(result: &Value) {
    let shop = result["place_body"].as_str().unwrap_or_default();
    assert!(shop.starts_with("The shop faces the water."), "{result}");
    for (id, prose) in [
        ("aldric", "Aldric sweeps the shop"),
        ("mira", "Mira keeps the shop neat"),
        ("rowan", "Rowan keeps the shop"),
    ] {
        let shown = result["cast"][id].as_str().unwrap_or_default();
        assert!(shown.starts_with(prose), "{result}");
    }
    assert!(result["cast"].get("bram").is_none(), "{result}");
}

/// The note is the one whose text is `text`, left to the ids `to_ids` lists, joined by `, `.
#[then(
    expr = "the perceive as Mira holds the cast's prose and Mira's note {string} to {string}, with no place"
)]
fn miras_perceive_holds_her_note(world: &mut World, text: String, to_ids: String) {
    let result = read_perceive_result(world, "mira");
    assert_shop_prose(&result);
    let notes = result["notes"]
        .as_array()
        .unwrap_or_else(|| panic!("{result}"));
    let note = (notes.iter())
        .find(|note| note["text"] == text.as_str())
        .unwrap_or_else(|| panic!("{result}"));
    assert_eq!(host::join_ids(&note["to"]), to_ids, "{note}");
    assert!(note.get("place").is_none(), "{note}");
}

#[then(expr = "the perceive as Rowan holds the cast's prose but no notes")]
fn rowans_perceive_holds_no_notes(world: &mut World) {
    let result = read_perceive_result(world, "rowan");
    assert_shop_prose(&result);
    assert!(result.get("notes").is_none(), "{result}");
}

#[then(expr = "the player saw Mira say hello")]
async fn the_player_saw_mira_say_hello(world: &mut World) {
    super::speech::wait_for_line(world, "rowan", world.player_text_offset, "Mira: hello").await;
}

#[then(expr = "the model's next call carries the refusal {string} as the tool result")]
fn the_next_call_carries_the_refusal(world: &mut World, code: String) {
    let refusal = format!("\"kind\":\"refused\",\"code\":\"{code}\"");
    let calls = world.model.calls();
    assert!(
        matches!(calls[1].last(), Some(model::Message::Tool { content, .. }) if content.contains(&refusal)),
        "{:?}",
        calls[1].last()
    );
}

#[then(expr = "the scripted model queues wait for Mira and ends the turn")]
fn the_model_queues_wait_and_ends_the_turn(world: &mut World) {
    let results = read_last_results(world);
    assert_eq!(results.len(), 3, "{results:?}");
    assert!(results[1].1.contains("\"kind\":\"queued\""), "{results:?}");
    assert!(results[1].1.contains("\"actor\":\"mira\""), "{results:?}");
    assert!(
        results[2].1.contains("\"kind\":\"committed\""),
        "{results:?}"
    );
}

#[then(expr = "one round is committed")]
#[then(expr = "the client commits the round itself")]
async fn one_round_is_committed(world: &mut World) {
    assert_eq!(
        host::wait_rounds_to_view(world, world.player_text_offset)
            .await
            .len(),
        1
    );
}

#[then(expr = "the round resolves the player's, Mira's and Aldric's verbs together")]
async fn the_round_resolves_three_verbs(world: &mut World) {
    assert_one_round_plays(world, &["rowan", "mira", "aldric"]).await;
}

/// The first player hears one round, and each of `actor_ids` acted in the last round played.
pub(super) async fn assert_one_round_plays(world: &World, actor_ids: &[&str]) {
    let rounds = host::wait_rounds_to_view(world, world.player_text_offset).await;
    assert_eq!(rounds.len(), 1, "{rounds:?}");
    let now = replay_world(host::find_pack(world));
    for actor_id in actor_ids {
        let last_act_round = read_act(&now, actor_id).last_act_round;
        assert_eq!(last_act_round, now.round_index, "{actor_id}");
    }
}

#[then(expr = "the player sees the GM narrate the result, not the dice")]
async fn the_player_sees_the_narration(world: &mut World) {
    let seen = host::wait_player_from(world, world.player_text_offset, NARRATION).await;
    assert!(!seen.contains("\"dice\""), "{seen}");
}

#[then(expr = "the GM reports that the model call limit stopped its turn after {int} calls")]
async fn the_gm_reports_the_model_call_limit(world: &mut World, count: usize) {
    let gm = world.ai_gm.as_ref().expect("the AI GM runs");
    let warning = format!("model call limit: the GM turn stopped after {count} model calls");
    wait::text_after(&gm.err, 0, &warning).await;
}

#[then(expr = "the AI GM is still connected")]
fn the_ai_gm_is_still_connected(world: &mut World) {
    let gm = world.ai_gm.as_ref().expect("the AI GM runs");
    assert!(
        !gm.thread.is_finished(),
        "{}",
        crate::support::read_text(&gm.err)
    );
}
