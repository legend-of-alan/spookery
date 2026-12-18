//! What the model GM reads: the keys of each observation and tool result, the system message
//! and tool descriptions that explain them, the exits and items a perceive shows, and the
//! text rules showed players kept in `tape_lines`.

use std::collections::BTreeSet;

use cucumber::{gherkin::Step, then, when};
use serde_json::Value;
use spookery::agent::{model, TOOLS};
use spookery_engine::testing::replay_world;

use crate::World;

use super::ai_gm_loop::read_perceive_result;
use super::ai_gm_loop::{list_turn_observations, wait_observation_with};
use super::host::{self, wait};
use super::scripted_gm::HOLD;

#[when(expr = "the player says {string} to the AI GM")]
async fn the_player_says_to_the_ai_gm(world: &mut World, text: String) {
    super::ai_gm_loop::say_as_player(world, &text).await;
}

#[when(
    expr = "the model's next turn perceives as Harbormouse, has Briar answer, and queues Briar's strike on Harbormouse, then ends the turn"
)]
fn the_next_turn_perceives_says_and_queues(world: &mut World) {
    world.model.push(&[
        ("perceive", r#"{"as":"harbormouse"}"#),
        (
            "say",
            r#"{"to":{"actor":"harbormouse"},"text":"Ask, then.","as":"briar"}"#,
        ),
        (
            "queue",
            r#"{"actor":"briar","verb":"strike","target":"harbormouse"}"#,
        ),
    ]);
    world.model.push(&[("end_turn", "{}")]);
    world.world_time_before_ticks = replay_world(host::find_pack(world)).world_time;
}

/// The observation the last model call opened with.
fn read_last_observation(world: &World) -> Value {
    let observations = list_turn_observations(world);
    observations.last().cloned().expect("a turn observation")
}

/// The keys of `value` and of every object in a list inside it, the keys of a map such as
/// `cast` left out.
fn collect_keys(value: &Value, keys: &mut BTreeSet<String>) {
    let Some(object) = value.as_object() else {
        return;
    };
    for (key, field) in object {
        keys.insert(key.clone());
        for entry in field.as_array().into_iter().flatten() {
            collect_keys(entry, keys);
        }
    }
}

/// The keys of `value` itself, joined by `, ` in order.
fn join_top_keys(value: &Value) -> String {
    let object = value.as_object().unwrap_or_else(|| panic!("{value}"));
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    keys.into_iter().collect::<Vec<_>>().join(", ")
}

/// `keys` is every key of the observation, joined by `, ` in order.
#[then(expr = "that turn's observation holds exactly {string}")]
fn that_turns_observation_holds_exactly(world: &mut World, keys: String) {
    let observation = read_last_observation(world);
    assert_eq!(join_top_keys(&observation), keys, "{observation}");
}

#[then(expr = "that turn's observation shows the world time before the round")]
fn that_turns_observation_shows_the_world_time(world: &mut World) {
    let observation = read_last_observation(world);
    let world_time = observation["world_time"].as_u64();
    assert_eq!(
        world_time,
        Some(world.world_time_before_ticks),
        "{observation}"
    );
}

/// `queued` lists each queued verb as `actor verb target`, joined by `, `.
#[then(expr = "that turn's queued verbs hold {string}")]
fn that_turns_queued_verbs_hold(world: &mut World, queued: String) {
    let observation = read_last_observation(world);
    let listed: Vec<String> = (observation["queued_verbs"].as_array().into_iter().flatten())
        .map(|entry| join_values(entry, &["actor", "verb", "target"]))
        .collect();
    assert_eq!(listed.join(", "), queued, "{observation}");
}

/// The string values `entry` holds under `keys`, joined by spaces.
fn join_values(entry: &Value, keys: &[&str]) -> String {
    let values: Vec<&str> = keys.iter().filter_map(|key| entry[key].as_str()).collect();
    values.join(" ")
}

#[then(expr = "that turn's tape lines hold {string} from {string}, heard by {string}")]
fn that_turns_tape_lines_hold(world: &mut World, text: String, from: String, heard_by: String) {
    let observation = read_last_observation(world);
    let lines = observation["tape_lines"].as_array().expect("tape_lines");
    let line = (lines.iter())
        .find(|line| line["text"] == text.as_str())
        .unwrap_or_else(|| panic!("{observation}"));
    assert_eq!(line["from"], from.as_str(), "{line}");
    assert_eq!(host::join_ids(&line["recipients"]), heard_by, "{line}");
    assert_eq!(join_top_keys(line), "from, recipients, text, to", "{line}");
}

/// The tool results of the model's last call, each beside the id of the tool it answers.
fn list_tool_results(world: &World) -> Vec<(String, Value)> {
    let calls = world.model.calls();
    let call = calls.last().expect("a model call");
    let mut tool_ids = Vec::new();
    let mut results = Vec::new();
    for message in call {
        match message {
            model::Message::Assistant { tool_calls } => {
                tool_ids = (tool_calls.iter())
                    .map(|tool_call| tool_call.tool_id.clone())
                    .collect();
                tool_ids.reverse();
            }
            model::Message::Tool { content, .. } => {
                let tool_id = tool_ids.pop().expect("a tool call for each result");
                let result = serde_json::from_str(content).unwrap_or_else(|_| panic!("{content}"));
                results.push((tool_id, result));
            }
            _ => {}
        }
    }
    results
}

/// Each row names a tool and every key of its result, joined by `, ` in order.
#[then(expr = "that turn's tool results hold exactly these keys:")]
fn that_turns_tool_results_hold_exactly(world: &mut World, step: &Step) {
    let results = list_tool_results(world);
    let table = step.table.as_ref().expect("a table of tools and keys");
    for row in table.rows.iter().skip(1) {
        let (tool_id, keys) = (&row[0], &row[1]);
        let (_, result) = (results.iter())
            .find(|(id, _)| id == tool_id)
            .unwrap_or_else(|| panic!("no {tool_id} result\n{results:?}"));
        assert_eq!(&join_top_keys(result), keys, "{result}");
    }
}

#[then(expr = "the end_turn result changes no act count")]
fn the_end_turn_result_changes_no_act_count(world: &mut World) {
    let results = list_tool_results(world);
    let (_, committed) = (results.iter())
        .find(|(tool_id, _)| tool_id == "end_turn")
        .unwrap_or_else(|| panic!("{results:?}"));
    let changed_keys = committed["changed_keys"].as_array().expect("changed_keys");
    assert!(!changed_keys.is_empty(), "{committed}");
    for key in changed_keys.iter().filter_map(Value::as_str) {
        let counts_acts = key.contains("_act_round") || key.contains("_acts_this_window");
        assert!(!counts_acts, "{committed}");
    }
}

#[then(expr = "the system message names each key of that observation")]
fn the_system_message_names_each_key(world: &mut World) {
    let calls = world.model.calls();
    let system = calls.last().and_then(|call| match call.first() {
        Some(model::Message::System { content }) => Some(content.clone()),
        _ => None,
    });
    let system = system.expect("a system message");
    let mut keys = BTreeSet::new();
    collect_keys(&read_last_observation(world), &mut keys);
    for key in keys {
        assert!(system.contains(&format!("`{key}`")), "{key}\n{system}");
    }
}

#[then(expr = "each tool's description names each key of its result")]
fn each_tool_description_names_its_keys(world: &mut World) {
    for (tool_id, result) in list_tool_results(world) {
        let description = (TOOLS.as_array().into_iter().flatten())
            .find(|tool| tool["function"]["name"] == tool_id.as_str())
            .and_then(|tool| tool["function"]["description"].as_str())
            .unwrap_or_else(|| panic!("no tool {tool_id}"));
        let mut keys = BTreeSet::new();
        collect_keys(&result, &mut keys);
        for key in keys {
            assert!(
                description.contains(&format!("`{key}`")),
                "{tool_id} {key}\n{description}"
            );
        }
    }
}

/// `keys` are the parameters the model's `queue` tool offers, joined by `, ` in order.
#[then(expr = "the model's queue parameters are {string}")]
fn the_queue_parameters_are(_world: &mut World, keys: String) {
    let queue = (TOOLS.as_array().into_iter().flatten())
        .find(|tool| tool["function"]["name"] == "queue")
        .expect("a queue tool");
    let parameters = &queue["function"]["parameters"]["properties"];
    assert_eq!(join_top_keys(parameters), keys, "{parameters}");
}

#[when(
    expr = "Harbormouse queues {string} for the AI GM and says {string} while the model's turn runs"
)]
async fn harbormouse_queues_and_says_during_the_turn(
    world: &mut World,
    line: String,
    text: String,
) {
    world.model.hold_next();
    world.model.push(&[]);
    let call_count = world.model.calls().len();
    let actor_id = host::find_first_player(world).actor_id.clone();
    host::send_actor_line(world, &actor_id, &line, "\"kind\":\"queued\"").await;
    wait::until("the held model call", async || {
        match world.model.calls().len() {
            count if count > call_count => Ok(()),
            count => Err(count),
        }
    })
    .await;
    host::send_player_line(world, &format!("say {text}"), "\"kind\":\"say\"").await;
    let gm = world.ai_gm.as_ref().expect("the AI GM runs");
    gm.advance(HOLD).await;
    world.last_observation = wait_observation_with(world, &text).await;
}

#[when(expr = "the player says {string}, then queues {string}, and the round commits")]
async fn the_player_says_then_queues_and_the_round_commits(
    world: &mut World,
    text: String,
    line: String,
) {
    let offset = host::read_player_text_offset(world);
    host::send_player_line(world, &format!("say {text}"), "\"kind\":\"say\"").await;
    host::send_player_line(world, &line, "\"kind\":\"queued\"").await;
    host::wait_rounds_to_view(world, offset).await;
}

#[then(expr = "that observation's last_commit holds no show_effects")]
fn that_last_commit_holds_no_show_effects(world: &mut World) {
    let observation = &world.last_observation;
    let last_commit = &observation["last_commit"];
    assert!(last_commit.is_object(), "{observation}");
    assert!(last_commit.get("show_effects").is_none(), "{observation}");
}

/// Each row is one tape line, oldest first: who it is from, its text, and who heard it,
/// joined by `, `.
#[then(expr = "that observation's tape lines read:")]
fn that_observations_tape_lines_read(world: &mut World, step: &Step) {
    let observation = &world.last_observation;
    let lines = observation["tape_lines"].as_array().expect("tape_lines");
    let listed: Vec<Vec<String>> = (lines.iter())
        .map(|line| {
            vec![
                line["from"].as_str().unwrap_or_default().to_string(),
                line["text"].as_str().unwrap_or_default().to_string(),
                host::join_ids(&line["recipients"]),
            ]
        })
        .collect();
    let table = step.table.as_ref().expect("a table of tape lines");
    let expected: Vec<Vec<String>> = table.rows.iter().skip(1).cloned().collect();
    assert_eq!(listed, expected, "{observation}");
}

#[then(expr = "the perceive as Mira holds the note {string} to {string}, lying in no place")]
fn miras_perceive_holds_the_note(world: &mut World, text: String, to: String) {
    let result = read_perceive_result(world, "mira");
    let notes = result["notes"]
        .as_array()
        .unwrap_or_else(|| panic!("{result}"));
    let note = (notes.iter())
        .find(|note| note["text"] == text.as_str())
        .unwrap_or_else(|| panic!("{result}"));
    assert_eq!(host::join_ids(&note["to"]), to, "{note}");
    assert_eq!(join_top_keys(note), "text, to", "{note}");
}

/// `exits` lists each exit as `path to place`, with ` locked` after a locked one, joined by
/// `, `.
#[then(expr = "the perceive as Rowan holds the exits {string}")]
fn rowans_perceive_holds_the_exits(world: &mut World, exits: String) {
    let result = read_perceive_result(world, "rowan");
    let listed: Vec<String> = (result["exits"].as_array().into_iter().flatten())
        .map(|exit| {
            let locked = if exit["locked"] == true {
                " locked"
            } else {
                ""
            };
            format!(
                "{} to {}{locked}",
                join_values(exit, &["path"]),
                join_values(exit, &["place"])
            )
        })
        .collect();
    assert_eq!(listed.join(", "), exits, "{result}");
}

/// `items` lists each item lying in the place as `id count`, joined by `, `.
#[then(expr = "the perceive as Rowan holds {string} lying in the place and carries nothing")]
fn rowans_perceive_holds_the_place_items(world: &mut World, items: String) {
    let result = read_perceive_result(world, "rowan");
    let listed: Vec<String> = (result["place_items"].as_array().into_iter().flatten())
        .map(|item| format!("{} {}", join_values(item, &["id"]), item["count"]))
        .collect();
    assert_eq!(listed.join(", "), items, "{result}");
    assert_eq!(result["items_carried"], serde_json::json!([]), "{result}");
}
