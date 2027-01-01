//! The AI GM's turn loop against a real host: perceive first, carry the pack's gm_brief,
//! recover from a refusal, queue several NPCs, stop at the model call limit and outwait the
//! GM turn's step timeout.

use std::fs;
use std::path::Path;
use std::time::Duration;

use cucumber::{given, then, when};
use serde_json::Value;
use spookery::agent::{model, SETTLE};
use spookery_engine::testing::{read_act, replace_habits, replay_world, turn_off_habits};

use crate::support::{self, copy_pack};
use crate::World;

use super::host::{self, wait};
use super::scripted_gm::{find_ai_gm, read_tool_results, start_ai_gm};

/// The longest the agent lets one step of a GM turn take.
const STEP_TIMEOUT: Duration = Duration::from_secs(300);

const QUEUE_MIRA_WAIT: (&str, &str) = ("queue", r#"{"actor":"mira","verb":"wait"}"#);
pub(super) const QUEUE_BRIAR_STRIKE: (&str, &str) = (
    "queue",
    r#"{"actor":"briar","verb":"strike","target":"harbormouse"}"#,
);
const NARRATION: &str = "The street opens past the shop door.";

/// `doze` keeps its actor busy for 2 ticks.
const DOZE_VERB: &str = "
  - { id: doze, when: { verb: doze }, cost: { ticks: 2 }, do: [] }
";

#[given(expr = "a docks session with a claimed PC and the NPC Mira in the shop")]
#[given(expr = "a docks session with a claimed PC and the NPCs Mira and Aldric in the shop")]
async fn a_docks_session_with_npcs_in_the_shop(world: &mut World) {
    start_docks_session_with_mira(world, |_| {}).await;
}

#[given(
    expr = "a docks session with a claimed PC, the NPC Mira in the shop, Aldric on a tile two high, and a shown and a hidden meter on the shop and on the world"
)]
async fn a_docks_session_with_mira_and_area_and_world_meters(world: &mut World) {
    start_docks_session_with_mira(world, write_raised_tile_and_meters).await;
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
        add_area_gm_notes(pack, "docks_shop", &shop_notes);
        add_area_gm_notes(pack, "loft", &"n".repeat(loft_notes_chars));
        crate::support::match_save_to_pack(pack);
    })
    .await;
}

/// Gives the area `area_id` the `gm_notes` `notes`.
fn add_area_gm_notes(pack: &Path, area_id: &str, notes: &str) {
    let area_path = pack.join(format!("world/areas/{area_id}.yaml"));
    support::append(&area_path, &format!("gm_notes: {notes}\n"));
}

/// Shows the shop's `comfort` at 2 and a world meter `omen` at 1, and gives the shop `damp` and
/// the world `doom`, which stay hidden.
fn write_raised_tile_and_meters(pack: &Path) {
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
    let shop_path = pack.join("world/areas/docks_shop.yaml");
    let shop_yaml = fs::read_to_string(&shop_path).unwrap();
    let max_line = "    max: 3\n";
    assert!(shop_yaml.contains(max_line), "{shop_yaml}");
    let shop_meters_yaml = format!("{max_line}{shown_line}{}", build_meter_yaml("damp", ""));
    let size_line = "  size: [5, 4]\n";
    let raised_tile_yaml = "  tiles:\n    - { rect: [[4, 1], [4, 1]], elevation: 2 }\n";
    assert!(shop_yaml.contains(size_line), "{shop_yaml}");
    let shop_yaml = shop_yaml.replace(size_line, &format!("{size_line}{raised_tile_yaml}"));
    fs::write(shop_path, shop_yaml.replace(max_line, &shop_meters_yaml)).unwrap();
    support::match_save_to_pack(pack);
}

/// Copies the docks pack, turns its habits off, has `edit_pack` change its files,
/// moves Mira to the shop, and claims a PC. The files have to be on disk before the host starts.
async fn start_docks_session_with_mira(world: &mut World, edit_pack: impl FnOnce(&Path)) {
    let pack = copy_pack("docks", "ai-gm-loop");
    turn_off_habits(&pack);
    edit_pack(&pack);
    crate::support::edit_save(&pack, |now| {
        support::set_area(now, "mira", "docks_shop");
    });
    let ecs_world = replay_world(&pack);
    for npc in ["mira", "aldric"] {
        assert_eq!(support::read_area_id(&ecs_world, npc), "docks_shop");
    }
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with Harbormouse claimed beside Briar")]
async fn a_docks_session_with_harbormouse_beside_briar(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-round");
    host::serve_in_process(world, &pack).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with a claimed PC and the AI GM connected")]
async fn a_docks_session_with_a_claimed_pc_and_the_ai_gm(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-quiet");
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
    start_ai_gm_once(world).await;
}

/// Mira and Aldric each have two habits with the same score that restock the shop, at once or after
/// 2 ticks. No other NPC has any.
#[given(
    regex = r"^a claimed PC beside Mira and Aldric, whose restock habits tie(?: and (take 2 ticks))?, and the AI GM connected$"
)]
async fn the_ai_gm_and_a_pc_beside_mira_and_aldric(world: &mut World, cost: String) {
    let cost_yaml = if cost.is_empty() {
        ""
    } else {
        "cost: { ticks: 2 }, "
    };
    let rules_yaml = ["restock", "refill"].map(|habit_id| {
        format!("  - {{ id: {habit_id}, when: habit, {cost_yaml}do: [item: {{ of: 'area:docks_shop', tile: [2, 0], id: lamp_oil, add: 1 }}] }}\n")
    });
    start_docks_session_with_mira(world, |pack| {
        support::append(&pack.join("rules/verbs.yaml"), DOZE_VERB);
        for npc_id in ["mira", "aldric"] {
            replace_habits(pack, npc_id, &rules_yaml.concat());
        }
    })
    .await;
    start_ai_gm_once(world).await;
}

#[given(expr = "a scripted model that perceives as Mira, then has Mira say hello")]
fn a_model_that_perceives_first(world: &mut World) {
    world
        .model
        .push(&[("perceive", r#"{"scope":{"actor":"mira"}}"#)]);
    world.model.push(&[(
        "say",
        r#"{"to":{"area":"docks_shop"},"text":"hello","as":"mira"}"#,
    )]);
}

#[given(expr = "a scripted model that perceives as Mira and as Rowan")]
fn a_model_that_perceives_mira_and_rowan(world: &mut World) {
    world.model.push(&[
        ("perceive", r#"{"scope":{"actor":"mira"}}"#),
        ("perceive", r#"{"scope":{"actor":"rowan"}}"#),
    ]);
}

#[given(expr = "a scripted model that perceives the shop and the world")]
fn a_model_that_perceives_the_shop_and_the_world(world: &mut World) {
    world.model.push(&[
        ("perceive", r#"{"scope":{"area":"docks_shop"}}"#),
        ("perceive", r#"{"scope":"world"}"#),
    ]);
}

#[given(expr = "a scripted model that perceives the shop, the street, the loft and as Mira")]
fn a_model_that_perceives_three_areas_and_mira(world: &mut World) {
    world.model.push(&[
        ("perceive", r#"{"scope":{"area":"docks_shop"}}"#),
        ("perceive", r#"{"scope":{"area":"docks_street"}}"#),
        ("perceive", r#"{"scope":{"area":"loft"}}"#),
        ("perceive", r#"{"scope":{"actor":"mira"}}"#),
    ]);
}

#[given(expr = "a scripted model that queues a verb Mira can't play")]
fn a_model_that_queues_a_bad_verb(world: &mut World) {
    world
        .model
        .push(&[("queue", r#"{"actor":"mira","verb":"fly"}"#)]);
    world.model.push(&[QUEUE_MIRA_WAIT]);
}

#[given(expr = "a scripted model that queues a verb for Mira with a hold and a verb for Aldric")]
fn a_model_that_queues_two_npcs(world: &mut World) {
    world.model.push(&[
        ("queue", r#"{"actor":"mira","verb":"wait","hold":true}"#),
        ("queue", r#"{"actor":"aldric","verb":"wait"}"#),
    ]);
}

#[when(expr = "the model's next turn narrates")]
fn the_next_turn_narrates(world: &mut World) {
    let say = format!(r#"{{"to":"session","text":"{NARRATION}"}}"#);
    world.model.push(&[("say", &say)]);
}

#[when(expr = "the model's next turn releases Mira")]
fn the_next_turn_releases_mira(world: &mut World) {
    (world.model).push(&[("queue", r#"{"actor":"mira","hold":false}"#)]);
}

#[given(
    expr = "a scripted model that queues Briar's strike on Harbormouse and answers with no tool call"
)]
fn a_model_that_queues_a_strike_and_stops(world: &mut World) {
    world.model.push(&[QUEUE_BRIAR_STRIKE]);
}

#[given(expr = "a scripted model that has Mira step to {string} and holds Aldric")]
fn a_model_that_has_mira_step(world: &mut World, tile: String) {
    let args = serde_json::json!({ "actor": "mira", "verb": "move", "target": tile });
    world.model.push(&[
        ("queue", &args.to_string()),
        ("queue", r#"{"actor":"aldric","hold":true}"#),
    ]);
}

#[then(expr = "the model read that Aldric's hold is queued")]
fn the_model_read_that_the_hold_is_queued(world: &mut World) {
    let results = read_last_results(world);
    let (_, result) = results.last().expect("a tool result");
    assert_eq!(
        result,
        r#"{"kind":"queued","actor":"aldric","verb":"hold"}"#
    );
}

#[then(regex = "^that observation shows (?:only (mira|aldric)|nobody) held$")]
fn that_observation_shows_held(world: &mut World, held_actor_id: String) {
    let actors = world.last_observation["actors"].as_array().expect("actors");
    let held_actors: Vec<_> = (actors.iter())
        .filter(|actor| actor.get("is_held").is_some())
        .map(|actor| (actor["id"].as_str(), &actor["is_held"]))
        .collect();
    let expected: Vec<_> = (!held_actor_id.is_empty())
        .then_some((Some(held_actor_id.as_str()), &Value::Bool(true)))
        .into_iter()
        .collect();
    assert_eq!(held_actors, expected);
}

#[then(expr = "Mira has stepped to {string}")]
fn mira_has_stepped_to(world: &mut World, tile: String) {
    let now = replay_world(host::find_pack(world));
    let [x, y] = support::read_transform(&now, "mira").position;
    assert_eq!(format!("{x},{y}"), tile);
}

#[given(expr = "a scripted model that only ever calls perceive")]
fn a_model_that_only_perceives(world: &mut World) {
    world
        .model
        .repeat(&[("perceive", r#"{"scope":{"actor":"rowan"}}"#)]);
}

/// Starts the AI GM with the scenario's model, unless it already runs.
pub(super) async fn start_ai_gm_once(world: &mut World) {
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

/// Starts the AI GM, has the player say `text`, reads the observation of the turn it started, and
/// waits until that turn is done.
pub(super) async fn say_as_player(world: &mut World, text: &str) {
    start_ai_gm_once(world).await;
    world.player_text_offset = host::read_player_text_offset(world);
    host::send_player_line(world, &format!("say {text}"), "\"kind\":\"say\"").await;
    world.last_observation = wait_observation_with(world, text).await;
    world.model.wait_past_script(find_ai_gm(world)).await;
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

/// Starts the AI GM, has `actor_id`'s player queue `line`, and moves the AI GM's clock on by
/// `SETTLE`.
async fn queue_as_player(world: &mut World, actor_id: &str, line: &str) {
    start_ai_gm_once(world).await;
    host::send_actor_line(world, actor_id, line, "\"kind\":\"queued\"").await;
    advance_ai_gm(world, SETTLE).await;
}

/// Moves the AI GM's clock on by `by`, once the host has sent it what the scenario did so far.
pub(super) async fn advance_ai_gm(world: &World, by: Duration) {
    host::settle(world).await;
    find_ai_gm(world).advance(by).await;
}

/// The player says `text`, and the model's call that shows it is read.
#[when(expr = "the player then says {string}")]
async fn the_player_then_says(world: &mut World, text: String) {
    host::send_player_line(world, &format!("say {text}"), "\"kind\":\"say\"").await;
    world.last_observation = wait_observation_with(world, &text).await;
}

#[when(expr = "the session stays quiet for longer than the GM turn's step timeout")]
async fn the_session_stays_quiet(world: &mut World) {
    find_ai_gm(world)
        .advance(STEP_TIMEOUT + Duration::from_secs(1))
        .await;
}

/// The tool results the model's last call carried, in order, each beside its tool's id.
pub(super) fn read_last_results(world: &World) -> Vec<(String, String)> {
    let calls = world.model.calls();
    read_tool_results(calls.last().expect("a model call"))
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

/// The last entry of the observation's `recent_rounds`.
pub(super) fn read_newest_round(observation: &Value) -> &Value {
    let recent_rounds = observation["recent_rounds"].as_array();
    (recent_rounds.and_then(|rounds| rounds.last())).unwrap_or_else(|| panic!("{observation}"))
}

#[then(expr = "that observation's newest round refuses {string}")]
fn that_observation_refuses(world: &mut World, refused: String) {
    let observation = &world.last_observation;
    let listed = super::round_output::list_refused_verbs(read_newest_round(observation));
    assert_eq!(listed, refused, "{observation}");
}

/// The observation of the first turn whose new player lines hold `text`.
pub(super) async fn wait_observation_with(world: &World, text: &str) -> Value {
    find_ai_gm(world)
        .advance_until(&format!("a model call that shows {text}"), async || {
            find_observation_with(world, text)
        })
        .await
}

/// The observation of the first turn whose new player lines hold `text`, or every turn's when
/// none does.
pub(super) fn find_observation_with(world: &World, text: &str) -> Result<Value, String> {
    let observations = list_turn_observations(world);
    let shows_text = |observation: &&Value| {
        let lines = observation["new_player_lines"].as_array();
        lines.is_some_and(|lines| lines.iter().any(|line| line["text"] == text))
    };
    (observations.iter().find(shows_text).cloned()).ok_or_else(|| format!("{observations:?}"))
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
    let shop = result["area_description"].as_str().unwrap_or_default();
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
    expr = "the perceive as Mira holds the cast's prose and Mira's note {string} to {string}, with no area"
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
    assert!(note.get("area").is_none(), "{note}");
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

#[then(expr = "the scripted model queues wait for Mira")]
fn the_model_queues_wait(world: &mut World) {
    let results = read_last_results(world);
    assert_eq!(results.len(), 2, "{results:?}");
    assert!(results[1].1.contains("\"kind\":\"queued\""), "{results:?}");
    assert!(results[1].1.contains("\"actor\":\"mira\""), "{results:?}");
}

/// The first player hears one round, and each of the actors `names` lists, joined by `, `,
/// acted in it.
#[then(expr = "that round played the verbs of {string}")]
async fn that_round_played_the_verbs_of(world: &mut World, names: String) {
    let rounds = host::wait_rounds_to_view(world, world.player_text_offset).await;
    assert_eq!(rounds.len(), 1, "{rounds:?}");
    let pack = host::find_pack(world);
    let defs = support::load_defs(pack);
    let now = replay_world(pack);
    for name in names.split(", ") {
        let last_act_round = read_act(&now, &support::resolve_id(&defs, name)).last_act_round;
        assert_eq!(last_act_round, now.round_index, "{name}");
    }
}

#[then(expr = "the player sees the GM narrate the result, not the dice")]
async fn the_player_sees_the_narration(world: &mut World) {
    let seen = advance_until_player_text(world, world.player_text_offset, NARRATION).await;
    assert!(!seen.contains("\"dice\""), "{seen}");
}

/// The text the first player got after `offset`, once the AI GM's turn has added `pattern` to it.
pub(super) async fn advance_until_player_text(
    world: &World,
    offset: usize,
    pattern: &str,
) -> String {
    find_ai_gm(world)
        .advance_until(pattern, async || {
            let added = host::read_player_text(world)[offset..].to_string();
            if added.contains(pattern) {
                Ok(added)
            } else {
                Err(added)
            }
        })
        .await
}

/// Runs heartbeats until the AI GM prints the warning.
#[then(expr = "the GM reports that the model call limit stopped its turn after {int} calls")]
async fn the_gm_reports_the_model_call_limit(world: &mut World, count: usize) {
    let gm = find_ai_gm(world);
    let warning = format!("model call limit: the GM turn stopped after {count} model calls");
    wait::until(&warning, async || {
        host::run_heartbeat(world).await;
        let err_text = support::read_text(&gm.err);
        err_text.contains(&warning).then_some(()).ok_or(err_text)
    })
    .await;
}

#[then(expr = "the AI GM is still connected")]
fn the_ai_gm_is_still_connected(world: &mut World) {
    let gm = find_ai_gm(world);
    assert!(
        !gm.thread.is_finished(),
        "{}",
        crate::support::read_text(&gm.err)
    );
}
