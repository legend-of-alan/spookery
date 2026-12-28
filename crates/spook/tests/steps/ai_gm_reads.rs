//! What the model GM reads: the keys of each observation and tool result, the system message
//! and tool descriptions that explain them, what a perceive shows of an actor, an area and the
//! world, the recent commits, where each actor is, and the text rules showed players kept in
//! `tape_lines`.

use std::collections::BTreeSet;

use cucumber::{gherkin::Step, then, when};
use serde_json::Value;
use spookery::agent::{model, TOOLS};
use spookery_engine::testing::replay_world;

use crate::support;
use crate::World;

use super::ai_gm_loop::{
    assert_shop_prose, find_perceive_result, read_last_results, read_perceive_result,
    wait_observation_with, QUEUE_BRIAR_STRIKE,
};
use super::host::{self, wait};
use super::scripted_gm::{read_tool_results, HOLD};

/// The keys whose object value holds ids or an audience rather than fields.
const KEYS_WITHOUT_FIELDS: [&str; 2] = ["cast", "to"];

/// Scripts the turn, and notes the world time before the round it commits.
#[when(
    expr = "the model's next turn perceives as Harbormouse, has Briar answer, and queues Briar's strike on Harbormouse, then ends the turn, noting the world time"
)]
fn the_next_turn_perceives_says_and_queues(world: &mut World) {
    world.model.push(&[
        ("perceive", r#"{"scope":{"actor":"harbormouse"}}"#),
        (
            "say",
            r#"{"to":{"actor":"harbormouse"},"text":"Ask, then.","as":"briar"}"#,
        ),
        QUEUE_BRIAR_STRIKE,
    ]);
    world.model.push(&[("end_turn", "{}")]);
    world.world_time_before_ticks = replay_world(host::find_pack(world)).world_time;
}

/// The keys of `value` and of every object and list entry inside it, but for those under
/// `KEYS_WITHOUT_FIELDS`.
fn collect_keys(value: &Value, keys: &mut BTreeSet<String>) {
    match value {
        Value::Object(object) => {
            for (key, field) in object {
                keys.insert(key.clone());
                if !KEYS_WITHOUT_FIELDS.contains(&key.as_str()) {
                    collect_keys(field, keys);
                }
            }
        }
        Value::Array(entries) => {
            for entry in entries {
                collect_keys(entry, keys);
            }
        }
        _ => {}
    }
}

/// The keys of `value` itself, sorted and joined by `, `.
fn join_top_keys(value: &Value) -> String {
    let object = value.as_object().unwrap_or_else(|| panic!("{value}"));
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    Vec::from_iter(keys).join(", ")
}

/// `keys` is every key of the observation, sorted and joined by `, `.
#[then(expr = "that observation holds exactly {string}")]
fn that_observation_holds_exactly(world: &mut World, keys: String) {
    let observation = &world.last_observation;
    assert_eq!(join_top_keys(observation), keys, "{observation}");
}

#[then(expr = "that observation shows the world time before the round")]
fn that_observation_shows_the_world_time(world: &mut World) {
    let observation = &world.last_observation;
    let world_time = observation["world_time"].as_u64();
    assert_eq!(
        world_time,
        Some(world.world_time_before_ticks),
        "{observation}"
    );
}

/// `recipient_ids` lists the line's recipients, joined by `, `.
#[then(
    expr = "that observation's tape line {string} from {string}, heard by {string}, holds only from, to, recipients and text"
)]
fn that_observations_tape_line_holds(
    world: &mut World,
    text: String,
    from: String,
    recipient_ids: String,
) {
    let observation = &world.last_observation;
    let lines = observation["tape_lines"].as_array().expect("tape_lines");
    let line = (lines.iter())
        .find(|line| line["text"] == text.as_str())
        .unwrap_or_else(|| panic!("{observation}"));
    assert_eq!(line["from"], from.as_str(), "{line}");
    assert_eq!(host::join_ids(&line["recipients"]), recipient_ids, "{line}");
    assert_eq!(join_top_keys(line), "from, recipients, text, to", "{line}");
}

/// The tool results of the model's last call as JSON, each beside its tool's id.
fn parse_last_results(world: &World) -> Vec<(String, Value)> {
    (read_last_results(world).into_iter())
        .map(|(tool_id, content)| {
            let result = serde_json::from_str(&content).unwrap_or_else(|_| panic!("{content}"));
            (tool_id, result)
        })
        .collect()
}

/// Each row names a tool and every key of its result, sorted and joined by `, `.
#[then(expr = "the model's tool results hold exactly these keys:")]
fn the_tool_results_hold_exactly(world: &mut World, step: &Step) {
    let results = parse_last_results(world);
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
    let results = parse_last_results(world);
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
    collect_keys(&world.last_observation, &mut keys);
    for key in keys {
        assert!(system.contains(&format!("`{key}`")), "{key}\n{system}");
    }
}

#[then(expr = "each tool's description names each key of its result")]
fn each_tool_description_names_its_keys(world: &mut World) {
    for (tool_id, result) in parse_last_results(world) {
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

/// `keys` are the parameters the model's `queue` tool offers, sorted and joined by `, `.
#[then(expr = "the model's queue parameters are {string}")]
fn the_queue_parameters_are(_world: &mut World, keys: String) {
    let queue = (TOOLS.as_array().into_iter().flatten())
        .find(|tool| tool["function"]["name"] == "queue")
        .expect("a queue tool");
    let parameters = &queue["function"]["parameters"]["properties"];
    assert_eq!(join_top_keys(parameters), keys, "{parameters}");
}

/// The model's call for the queued verb waits `HOLD`, and the player speaks while it waits.
#[when(expr = "{word} queues {string} for the AI GM and says {string} while the model's turn runs")]
async fn a_player_queues_and_says_during_the_turn(
    world: &mut World,
    actor_name: String,
    line: String,
    text: String,
) {
    let defs = support::load_defs(host::find_pack(world));
    let actor_id = support::resolve_id(&defs, &actor_name);
    world.model.hold_next();
    world.model.push(&[]);
    let call_count = world.model.calls().len();
    host::send_actor_line(world, &actor_id, &line, "\"kind\":\"queued\"").await;
    wait::until("the held model call", async || {
        match world.model.calls().len() {
            count if count > call_count => Ok(()),
            count => Err(count),
        }
    })
    .await;
    let say_line = format!("say {text}");
    host::send_actor_line(world, &actor_id, &say_line, "\"kind\":\"say\"").await;
    let gm = world.ai_gm.as_ref().expect("the AI GM runs");
    gm.advance(HOLD).await;
    world.last_observation = wait_observation_with(world, &text).await;
}

/// Returns once the committed round, the view after it and the model call that shows `text`
/// have arrived, so the next player line goes to a later model call.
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
    wait_observation_with(world, &text).await;
}

#[then(expr = "that observation's recent_commits hold {int} commit(s)")]
fn that_observations_recent_commits_hold(world: &mut World, count: usize) {
    let observation = &world.last_observation;
    let commits = (observation["recent_commits"].as_array()).expect("recent_commits");
    assert_eq!(commits.len(), count, "{observation}");
}

#[then(expr = "that observation's recent_commits hold no show_effects")]
fn that_observations_recent_commits_hold_no_show_effects(world: &mut World) {
    let observation = &world.last_observation;
    let commits = (observation["recent_commits"].as_array()).expect("recent_commits");
    for commit in commits {
        assert!(commit.get("show_effects").is_none(), "{observation}");
    }
}

/// Each entry is its `end_turn` result without `kind`. A strike shows no text, so neither
/// the entry nor the result has `show_effects`.
#[then(
    expr = "that observation's recent_commits are the last {int} of the {int} end_turn results, oldest first"
)]
fn that_observations_recent_commits_are(
    world: &mut World,
    kept_count: usize,
    end_turn_count: usize,
) {
    let calls = world.model.calls();
    let results = (calls.iter().map(|call| read_tool_results(call)))
        .find(|results| !results.is_empty())
        .expect("a call with tool results");
    let commits: Vec<Value> = (results.iter())
        .filter(|(tool_id, _)| tool_id == "end_turn")
        .map(|(_, content)| {
            let mut commit: Value = serde_json::from_str(content).expect("an end_turn result");
            commit.as_object_mut().expect("an object").remove("kind");
            commit
        })
        .collect();
    assert_eq!(commits.len(), end_turn_count, "{results:?}");
    let observation = &world.last_observation;
    let kept = Value::from(&commits[end_turn_count - kept_count..]);
    assert_eq!(observation["recent_commits"], kept, "{observation}");
}

/// `actors` lists each actor as `id area`, joined by `, `.
#[then(expr = "that observation's actors are at {string}")]
fn that_observations_actors_are_at(world: &mut World, actors: String) {
    let observation = &world.last_observation;
    let listed: Vec<String> = (observation["actors"].as_array().into_iter().flatten())
        .map(|actor| format!("{} {}", actor["id"], actor["area"]).replace('"', ""))
        .collect();
    assert_eq!(listed.join(", "), actors, "{observation}");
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

/// `exits` lists each exit as `render_exits` writes it.
#[then(expr = "the perceive as Rowan holds the exits {string}")]
fn rowans_perceive_holds_the_exits(world: &mut World, exits: String) {
    let result = read_perceive_result(world, "rowan");
    assert_eq!(render_exits(&result["exits"]), exits, "{result}");
}

/// Each exit as `id to area`, with ` locked` after a locked one, joined by `, `.
fn render_exits(exits: &Value) -> String {
    let render_exit = |exit: &Value| {
        let locked = if exit["locked"] == true {
            " locked"
        } else {
            ""
        };
        let (id, area) = (&exit["id"], &exit["area"]);
        format!("{id} to {area}{locked}").replace('"', "")
    };
    let exits: Vec<String> = (exits.as_array().into_iter().flatten())
        .map(render_exit)
        .collect();
    exits.join(", ")
}

/// Each entry's `id` and the value under `key`, joined by `, `.
fn render_entries(entries: &Value, key: &str) -> String {
    let entries: Vec<String> = (entries.as_array().into_iter().flatten())
        .map(|entry| format!("{} {}", entry["id"], entry[key]).replace('"', ""))
        .collect();
    entries.join(", ")
}

/// `items` lists each item lying in the area as `id count`, joined by `, `.
#[then(expr = "the perceive as Rowan holds {string} lying in the area and carries nothing")]
fn rowans_perceive_holds_the_area_items(world: &mut World, items: String) {
    let result = read_perceive_result(world, "rowan");
    assert_eq!(
        render_entries(&result["area_items"], "count"),
        items,
        "{result}"
    );
    assert_eq!(result["items_carried"], serde_json::json!([]), "{result}");
}

/// The result of the model's perceive of the shop.
fn read_shop_result(world: &World) -> Value {
    read_area_result(world, "docks_shop")
}

/// The result of the model's perceive of the area `area_id`, which has no `viewer`.
fn read_area_result(world: &World, area_id: &str) -> Value {
    find_perceive_result(world, |result| {
        result["area"] == area_id && result.get("viewer").is_none()
    })
}

/// The result of the model's perceive of the world.
fn read_world_result(world: &World) -> Value {
    find_perceive_result(world, |result| result.get("areas").is_some())
}

#[then(regex = r#"^the perceive of the (shop|street|world) holds exactly "([^"]*)"$"#)]
fn the_perceive_holds_exactly(world: &mut World, scope: String, keys: String) {
    let result = match scope.as_str() {
        "shop" => read_shop_result(world),
        "street" => read_area_result(world, "docks_street"),
        _ => read_world_result(world),
    };
    assert_eq!(join_top_keys(&result), keys, "{result}");
}

#[then(expr = "the perceive of the shop holds the gm_notes {string}")]
fn the_shop_perceive_holds_the_gm_notes(world: &mut World, notes: String) {
    let result = read_shop_result(world);
    assert_eq!(result["gm_notes"], notes, "{result}");
}

/// The pack repeats one letter for the loft's notes.
#[then(expr = "the perceive of the loft holds the first {int} characters of its gm_notes")]
fn the_loft_perceive_holds_the_first_gm_notes(world: &mut World, chars: usize) {
    let result = read_area_result(world, "loft");
    assert_eq!(result["gm_notes"], "n".repeat(chars), "{result}");
}

#[then(expr = "the player was sent a view and no gm_notes")]
fn the_player_was_sent_a_view_and_no_gm_notes(world: &mut World) {
    let text = host::read_player_text(world);
    assert!(text.contains("\"kind\":\"actor_view\""), "{text}");
    assert!(!text.contains("gm_notes"), "{text}");
}

#[then(expr = "the perceive as Mira holds no gm_notes")]
fn miras_perceive_holds_no_gm_notes(world: &mut World) {
    let result = read_perceive_result(world, "mira");
    assert!(result.get("gm_notes").is_none(), "{result}");
}

/// `actors_text` lists every actor in the shop as `id position rotation`, joined by `, `.
#[then(expr = "the perceive of the shop holds the actors {string} with the cast's prose")]
fn the_shop_perceive_holds_the_actors(world: &mut World, actors_text: String) {
    let result = read_shop_result(world);
    let actors = result["actors"].as_array().unwrap();
    let texts = actors.iter().map(|actor| {
        let [id, position, rotation] = ["id", "position", "rotation"].map(|key| &actor[key]);
        format!(
            "{} {position} {}",
            id.as_str().unwrap(),
            rotation.as_str().unwrap()
        )
    });
    assert_eq!(
        texts.collect::<Vec<_>>().join(", "),
        actors_text,
        "{result}"
    );
    assert_shop_prose(&result);
}

/// `items` lists each item as `id count` and `meters` each meter as `id value`, joined by `, `.
#[then(expr = "the perceive of the shop holds {string} lying in the area and the meter {string}")]
fn the_shop_perceive_holds_the_items_and_meters(world: &mut World, items: String, meters: String) {
    let result = read_shop_result(world);
    assert_eq!(
        render_entries(&result["area_items"], "count"),
        items,
        "{result}"
    );
    assert_eq!(
        render_entries(&result["meters"], "value"),
        meters,
        "{result}"
    );
}

/// `exits` lists each exit as `render_exits` writes it.
#[then(expr = "the perceive of the shop holds the exits {string}")]
fn the_shop_perceive_holds_the_exits(world: &mut World, exits: String) {
    let result = read_shop_result(world);
    assert_eq!(render_exits(&result["exits"]), exits, "{result}");
}

/// `meters` lists each world meter as `id value`, joined by `, `. Each row is one area: its id,
/// its name and its exits as `render_exits` writes them.
#[then(expr = "the perceive of the world holds the world meter {string} and exactly these areas:")]
fn the_world_perceive_holds_the_meter_and_areas(world: &mut World, step: &Step, meters: String) {
    let result = read_world_result(world);
    assert_eq!(
        render_entries(&result["world_meters"], "value"),
        meters,
        "{result}"
    );
    let listed: Vec<Vec<String>> = (result["areas"].as_array().into_iter().flatten())
        .map(|area| {
            assert_eq!(join_top_keys(area), "exits, id, name", "{area}");
            vec![
                area["id"].as_str().unwrap_or_default().to_string(),
                area["name"].as_str().unwrap_or_default().to_string(),
                render_exits(&area["exits"]),
            ]
        })
        .collect();
    let table = step.table.as_ref().expect("a table of areas");
    let expected: Vec<Vec<String>> = table.rows.iter().skip(1).cloned().collect();
    assert_eq!(listed, expected, "{result}");
}
