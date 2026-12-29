use std::fs;

use cucumber::{given, then, when};
use serde_json::Value;

use super::host;
use super::travel::begin_timed_exit;
use crate::support::edit_save;
use crate::support::{self, copy_pack};
use crate::World;

/// Wren is busy in Mira's rooms, so a commit fast-forwards, and Rowan's travel to the street
/// touches no claimed PC, so his verbs keep queue order. Rowan has no player, so the GM
/// drives him.
#[given(expr = "a docks session with a GM and a travelling wren claimed")]
async fn start_docks_with_gm_and_travelling_wren(world: &mut World) {
    let pack = copy_pack("docks", "round-output");
    support::set_travel_cost(&pack, "{ ticks: 10 }");
    let verbs_path = pack.join("rules/verbs.yaml");
    let mut verbs_text =
        fs::read_to_string(&verbs_path).unwrap_or_else(|err| panic!("read verbs: {err}"));
    verbs_text.push_str(
        "\n  - id: hit\n    when:\n      verb: hit\n    do:\n      - meter:\n          of: self\n          id: vigor\n          add: \"2d6\"\n",
    );
    fs::write(&verbs_path, verbs_text).unwrap_or_else(|err| panic!("write verbs: {err}"));
    support::match_save_to_pack(&pack);
    edit_save(&pack, |writer| {
        let until_ticks = writer.world_time + 30;
        begin_timed_exit(writer, "wren", until_ticks, "docks_shop", "stairs");
    });
    host::serve_in_process(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_actor(world, &pack, "wren").await;
    world.pack = Some(pack);
}

#[when(expr = "the GM queues {string} for {string}")]
async fn the_gm_queues_a_verb(world: &mut World, verb_id: String, actor_id: String) {
    queue_verb(world, &actor_id, &verb_id, None).await;
}

#[when(expr = "the GM queues a 10-tick travel for {string}")]
async fn the_gm_queues_a_ten_tick_travel(world: &mut World, actor_id: String) {
    queue_verb(world, &actor_id, "travel", Some("docks_shop.docks_street")).await;
}

/// Rowan stands in the gate yard beside Harbormouse, and `hail` shows a text to everyone
/// there.
#[given(
    expr = "a docks session with a stub GM, Harbormouse and Rowan claimed in the yard where a hail shows to everyone"
)]
async fn start_docks_with_two_players_in_the_yard(world: &mut World) {
    let pack = copy_pack("docks", "shown-twice");
    support::append(
        &pack.join("rules/verbs.yaml"),
        "\n  - id: hail\n    when:\n      verb: hail\n    do:\n      - show:\n          to: here\n          text: A hail rings across the yard.\n",
    );
    edit_save(&pack, |now| {
        support::set_area(now, "rowan", "gate_yard");
    });
    host::serve_in_process(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    host::claim_actor(world, &pack, "rowan").await;
    world.pack = Some(pack);
}

#[when(expr = "the GM queues {string} at {string} for {string}")]
async fn the_gm_queues_a_verb_at(
    world: &mut World,
    verb_id: String,
    target_id: String,
    actor_id: String,
) {
    queue_verb(world, &actor_id, &verb_id, Some(&target_id)).await;
}

/// `recipient_ids` are the ids who got `text`, joined by `, `.
#[then(expr = "the GM's round shows {string} once to {string}")]
fn the_gms_round_shows_a_line(world: &mut World, text: String, recipient_ids: String) {
    let recipient_lists = read_recipient_ids(world, &text);
    assert_eq!(recipient_lists, [recipient_ids], "{}", world.last_reply);
}

/// `refused` lists each refused verb as `actor verb CODE`, joined by `, `.
#[then(expr = "the GM's round refuses {string}")]
fn the_gms_round_refuses(world: &mut World, refused: String) {
    let payload = read_round_report(world);
    assert_eq!(
        list_refused_verbs(&payload),
        refused,
        "{}",
        world.last_reply
    );
}

/// A round report's `refused` verbs, each as `actor verb CODE`, joined by `, `.
pub(super) fn list_refused_verbs(payload: &Value) -> String {
    let refused_verbs = payload["refused"].as_array().cloned().unwrap_or_default();
    let field = |refused_verb: &Value, key: &str| {
        refused_verb[key].as_str().unwrap_or_default().to_string()
    };
    let listed: Vec<String> = refused_verbs
        .iter()
        .map(|refused_verb| {
            format!(
                "{} {} {}",
                field(refused_verb, "actor"),
                field(refused_verb, "verb"),
                field(refused_verb, "code")
            )
        })
        .collect();
    listed.join(", ")
}

#[then(expr = "the GM's round changes {string}")]
fn the_gms_round_changes(world: &mut World, key: String) {
    let payload = read_round_report(world);
    let keys = payload["changed_keys"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        keys.iter()
            .filter(|listed| listed.as_str() == Some(key.as_str()))
            .count(),
        1,
        "{}",
        world.last_reply
    );
}

#[then(expr = "the GM's round lists one roll")]
fn the_gms_round_lists_one_roll(world: &mut World) {
    let payload = read_round_report(world);
    let rolls = payload["rolls"]
        .as_array()
        .unwrap_or_else(|| panic!("rolls\n{}", world.last_reply));
    assert_eq!(rolls.len(), 1, "rolls\n{}", world.last_reply);
}

#[then(expr = "the GM's round lists the dice line")]
fn the_gms_round_lists_the_dice(world: &mut World) {
    let payload = read_round_report(world);
    let dice = payload["dice"]
        .as_array()
        .unwrap_or_else(|| panic!("no dice\n{}", world.last_reply));
    assert!(
        dice.iter()
            .any(|line| line.as_str().is_some_and(|line| line.contains("2d6 →"))),
        "dice lines did not list the roll\n{}",
        world.last_reply
    );
}

async fn queue_verb(world: &mut World, actor_id: &str, verb_id: &str, target_id: Option<&str>) {
    let target_arg = match target_id {
        Some(target_id) => format!(r#","target":"{target_id}""#),
        None => String::new(),
    };
    let args = format!(r#"{{"actor":"{actor_id}","verb":"{verb_id}"{target_arg}}}"#);
    let text = host::send_gm_command(world, "queue", &args).await;
    assert_eq!(
        host::read_reply(&text)["kind"],
        "queued",
        "queue {verb_id} for {actor_id}\n{text}"
    );
}

/// The `report` of the `round` message in `last_reply`.
pub(super) fn read_round_report(world: &World) -> Value {
    host::read_reply(&world.last_reply)["report"].clone()
}

/// The recipients of each `show_effects` entry whose text reads `text`, joined by `, `.
fn read_recipient_ids(world: &World, text: &str) -> Vec<String> {
    let payload = read_round_report(world);
    let show_effects = payload["show_effects"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    show_effects
        .iter()
        .filter(|show_effect| show_effect["text"] == text)
        .map(|show_effect| {
            let recipient_ids = show_effect["recipients"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let recipient_ids: Vec<&str> = recipient_ids.iter().filter_map(Value::as_str).collect();
            recipient_ids.join(", ")
        })
        .collect()
}
