use spookery_engine::testing::{is_busy, replay_world};
use spookery_engine::{component, entity};
use std::fs;

use cucumber::{given, then, when};
use serde_json::Value;

use super::host;
use super::travel::start_walk;
use crate::support::edit_save;
use crate::support::{self, copy_pack};
use crate::World;

/// Wren is busy in Mira's rooms, so a commit fast-forwards, and Rowan's travel to the street
/// touches no claimed PC, so his verbs keep queue order. Rowan has no player, so the GM
/// drives him.
#[given(expr = "a docks session with a GM and a travelling wren claimed")]
async fn start_docks_with_gm_and_travelling_wren(world: &mut World) {
    let pack = copy_pack("docks", "round-output");
    let cost_text = "    cost:\n      ticks: 10\n";
    support::split_path(&pack, ["docks_shop", "docks_street"], [cost_text, ""]);
    let verbs_path = pack.join("rules/verbs.yaml");
    let mut verbs_text =
        fs::read_to_string(&verbs_path).unwrap_or_else(|err| panic!("read verbs: {err}"));
    verbs_text.push_str(
        "\n  - id: hit\n    when:\n      verb: hit\n    do:\n      - meter:\n          of: self\n          id: vigor\n          add: \"2d6\"\n",
    );
    fs::write(&verbs_path, verbs_text).unwrap_or_else(|err| panic!("write verbs: {err}"));
    support::match_save_to_pack(&pack);
    let defs = support::load_defs(&pack);
    edit_save(&pack, |writer| {
        let until_ticks = writer.world_time + 30;
        start_walk(&defs, writer, "wren", until_ticks, "docks_shop", "stairs");
    });
    host::listen(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_actor(world, &pack, "wren").await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with rowan and wren claimed and no GM")]
async fn start_docks_with_rowan_and_wren_and_no_gm(world: &mut World) {
    let pack = copy_pack("docks", "round-output-busy");
    let defs = support::load_defs(&pack);
    edit_save(&pack, |writer| {
        let until_ticks = writer.world_time + 10;
        start_walk(
            &defs,
            writer,
            "rowan",
            until_ticks,
            "docks_shop",
            "docks_shop.docks_street",
        );
        start_walk(
            &defs,
            writer,
            "wren",
            until_ticks,
            "docks_street",
            "docks_shop.docks_street",
        );
    });
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, "rowan").await;
    host::claim_actor(world, &pack, "wren").await;
    world.pack = Some(pack);
}

#[given(expr = "both players are travelling")]
fn both_players_are_travelling(world: &mut World) {
    let replayed = replay_world(host::find_pack(world));
    for actor in ["rowan", "wren"] {
        assert!(is_busy(&replayed, actor), "{actor} is not travelling");
    }
}

#[when(expr = "the GM queues {string} for {string}")]
async fn the_gm_queues_a_verb(world: &mut World, verb_id: String, actor_id: String) {
    queue_verb(world, &actor_id, &verb_id, None).await;
}

#[when(expr = "the GM queues a 10-tick travel for {string}")]
async fn the_gm_queues_a_ten_tick_travel(world: &mut World, actor_id: String) {
    queue_verb(world, &actor_id, "travel", Some("docks_shop.docks_street")).await;
}

#[when(expr = "{string} sends a verb")]
async fn the_player_sends_a_verb(world: &mut World, actor_id: String) {
    host::wait_stdout(world, "both players printed", |text| {
        text.matches(STATUS_LINE).count() >= 2
    })
    .await;
    let host_len = host::read_stdout(world).len();
    let actor_len = host::read_actor_text(world, &actor_id).len();
    let wren_len = host::read_actor_text(world, "wren").len();
    world.player_text_offset = actor_len;
    world.host_text_offset = host_len;
    world.wren_text_offset = wren_len;
    host::write_actor_line(world, &actor_id, "wait");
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
        (now.get_mut::<component::Position>(&entity::Id::Actor("rowan".into())))
            .set("gate_yard")
            .unwrap();
    });
    host::listen(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    host::claim_actor(world, &pack, "rowan").await;
    world.pack = Some(pack);
}

/// Wren walks the stairs for two rounds while Briar, as her habit, whistles to her each round.
#[given(
    expr = "a docks session with a GM and wren claimed on a two-round walk while Briar whistles to her"
)]
async fn start_docks_with_wren_walking_and_briar_whistling(world: &mut World) {
    let pack = copy_pack("docks", "fast-forward");
    let briar_path = pack.join("cast/briar.md");
    let briar_text =
        fs::read_to_string(&briar_path).unwrap_or_else(|err| panic!("read briar: {err}"));
    let whistle = "rules:\n  - id: whistle\n    when: habit\n    do:\n      - show:\n          to: wren\n          text: Briar whistles.\n";
    let next_text = briar_text.replacen("rules:\n", whistle, 1);
    assert_ne!(briar_text, next_text, "the whistle was not added");
    fs::write(&briar_path, next_text).unwrap_or_else(|err| panic!("write briar: {err}"));
    support::match_save_to_pack(&pack);
    let defs = support::load_defs(&pack);
    edit_save(&pack, |writer| {
        let until_ticks = writer.world_time + 10;
        start_walk(&defs, writer, "wren", until_ticks, "docks_shop", "stairs");
    });
    host::listen(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_actor(world, &pack, "wren").await;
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
#[then(expr = "the commit reply shows {string} once to {string}")]
fn the_commit_reply_shows_a_line(world: &mut World, text: String, recipient_ids: String) {
    let recipient_lists = read_recipient_ids(world, &text);
    assert_eq!(recipient_lists, [recipient_ids], "{}", world.last_reply);
}

#[then(expr = "the commit reply shows {string} to {string} once for each round it played")]
fn the_commit_reply_shows_a_line_each_round(world: &mut World, text: String, recipient_id: String) {
    let round_count = host::read_messages(&world.last_reply)
        .iter()
        .filter(|message| message["payload"]["kind"] == "round")
        .count();
    assert!(round_count > 1, "not a fast-forward\n{}", world.last_reply);
    let recipient_lists = read_recipient_ids(world, &text);
    assert_eq!(
        recipient_lists,
        vec![recipient_id; round_count],
        "{}",
        world.last_reply
    );
}

/// `actor_ids` are the ids the GM's `status` lists in `waiting_on`, joined by `, `.
#[then(expr = "the status waits on {string}")]
async fn the_status_waits_on(world: &mut World, actor_ids: String) {
    let status = host::call_status(world).await;
    let waiting_on = host::join_ids(&status["waiting_on"]);
    assert_eq!(waiting_on, actor_ids, "{status}");
}

/// `refused` lists each refused verb as `actor verb CODE`, joined by `, `.
#[then(expr = "the commit reply refuses {string}")]
fn the_commit_reply_refuses(world: &mut World, refused: String) {
    let payload = read_commit_payload(world);
    assert_eq!(
        list_refused_verbs(&payload),
        refused,
        "{}",
        world.last_reply
    );
}

/// A commit reply's `refused` verbs, each as `actor verb CODE`, joined by `, `.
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

#[then(expr = "the commit reply names a journal file")]
fn the_commit_reply_names_the_journal_file(world: &mut World) {
    let payload = read_commit_payload(world);
    assert!(payload["journal_path"].is_string(), "{}", world.last_reply);
}

#[then(expr = "the commit reply changes {string}")]
fn the_commit_reply_changes(world: &mut World, key: String) {
    let payload = read_commit_payload(world);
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

#[then(expr = "the commit reply lists one roll")]
fn the_commit_reply_lists_one_roll(world: &mut World) {
    let payload = read_commit_payload(world);
    let rolls = payload["rolls"]
        .as_array()
        .unwrap_or_else(|| panic!("rolls\n{}", world.last_reply));
    assert_eq!(rolls.len(), 1, "rolls\n{}", world.last_reply);
}

#[then(expr = "the commit reply lists the committed round's dice line")]
fn the_commit_reply_lists_the_dice(world: &mut World) {
    let payload = read_commit_payload(world);
    let dice = payload["dice"]
        .as_array()
        .unwrap_or_else(|| panic!("no dice\n{}", world.last_reply));
    assert!(
        dice.iter()
            .any(|line| line.as_str().is_some_and(|line| line.contains("2d6 →"))),
        "dice lines did not list the committed roll\n{}",
        world.last_reply
    );
}

#[then(expr = "{string} gets a refused line with code {word}")]
async fn the_player_is_refused(world: &mut World, actor: String, code: String) {
    let added = host::wait_actor_from(world, &actor, world.player_text_offset, &code).await;
    assert!(added.contains(&format!("\"code\":\"{code}\"")), "{added}");
}

#[then(expr = "each player then gets one view after the refusal")]
async fn each_player_then_gets_one_view_after_the_refusal(world: &mut World) {
    let rowan = host::wait_actor_from(
        world,
        "rowan",
        world.player_text_offset,
        "\"kind\":\"actor_view\"",
    )
    .await;
    let busy_at = rowan
        .find("\"code\":\"BUSY\"")
        .unwrap_or_else(|| panic!("no refusal\n{rowan}"));
    let view_at = rowan
        .find("\"kind\":\"actor_view\"")
        .unwrap_or_else(|| panic!("no view\n{rowan}"));
    assert!(busy_at < view_at, "{rowan}");
    assert_eq!(
        rowan.matches("\"kind\":\"actor_view\"").count(),
        1,
        "{rowan}"
    );
    let wren_text_offset = world.wren_text_offset;
    let wren =
        host::wait_actor_from(world, "wren", wren_text_offset, "\"kind\":\"actor_view\"").await;
    assert_eq!(wren.matches("\"kind\":\"actor_view\"").count(), 1, "{wren}");
}

#[then(expr = "the host prints its status once")]
async fn the_host_prints_its_status_once(world: &mut World) {
    let host_text_offset = world.host_text_offset;
    let text = host::wait_stdout(world, "one status", |text| {
        text.len() > host_text_offset && text[host_text_offset..].contains(STATUS_LINE)
    })
    .await;
    let added = &text[host_text_offset..];
    assert_eq!(
        added.matches(STATUS_LINE).count(),
        1,
        "status was printed more than once\n{added}"
    );
}

const STATUS_LINE: &str = "meter mira shop_day 1 1";

async fn queue_verb(world: &mut World, actor_id: &str, verb_id: &str, target_id: Option<&str>) {
    let target_arg = match target_id {
        Some(target_id) => format!(r#","target":"{target_id}""#),
        None => String::new(),
    };
    let args = format!(r#"{{"actor":"{actor_id}","verb":"{verb_id}"{target_arg}}}"#);
    let text = host::send_gm_tool_call(world, 4, "queue", &args).await;
    assert_eq!(
        host::read_reply(&text)["kind"],
        "queued",
        "queue {verb_id} for {actor_id}\n{text}"
    );
}

fn read_commit_payload(world: &World) -> Value {
    host::read_reply(&world.last_reply)
}

/// The recipients of each `show_effects` entry whose text reads `text`, joined by `, `.
fn read_recipient_ids(world: &World, text: &str) -> Vec<String> {
    let payload = read_commit_payload(world);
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
