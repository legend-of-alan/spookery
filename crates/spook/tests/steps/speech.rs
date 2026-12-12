use spookery_engine::testing::{read_position_text, replay_world};
use std::fs;

use cucumber::{given, then, when};
use serde_json::Value;
use spookery::protocol::{HostMessage, HostPayload};
use spookery_client_ui::text;

use crate::support::{self, copy_pack};
use crate::World;

use super::host::{self, wait};

#[when(expr = "the player says {string}")]
async fn the_player_says(world: &mut World, text: String) {
    let _ = host::send_player_line(world, &format!("say {text}"), "\"kind\":\"say\"").await;
}

#[when(expr = "the player says {string} to the place")]
async fn the_player_says_to_the_place(world: &mut World, text: String) {
    let place = read_position_text(&replay_world(host::find_pack(world)), "rowan");
    let args = serde_json::json!({ "to": { "place": place }, "text": text });
    say_as_rowan(world, args).await;
}

#[when(expr = "the player says {string} to {word}")]
async fn the_player_says_to(world: &mut World, text: String, actor: String) {
    let args = serde_json::json!({ "to": { "actor": actor }, "text": text });
    say_as_rowan(world, args).await;
}

async fn say_as_rowan(world: &World, args: Value) {
    let connection = &host::find_player_client(world, "rowan").connection;
    let id = connection.send("say", args);
    let reply = connection.wait_reply(&id).await;
    assert!(reply.contains("\"kind\":\"say\""), "{reply}");
}

#[when(expr = "the GM says {string} to the place {string} as {string}")]
async fn the_gm_says_as(world: &mut World, text: String, place: String, speaker: String) {
    say_as_gm(world, text, place, Some(speaker)).await;
}

#[when(expr = "the GM says {string} to the place {string}")]
async fn the_gm_says_to_the_place(world: &mut World, text: String, place: String) {
    say_as_gm(world, text, place, None).await;
}

async fn say_as_gm(world: &mut World, text: String, place: String, speaker: Option<String>) {
    if host::find_live_mut(world).gm.is_none() {
        host::claim_gm(world).await;
    }
    world.pack_files_before = host::read_files(host::find_pack(world));
    let mut args = serde_json::json!({ "to": { "place": place }, "text": text });
    if let Some(speaker) = speaker {
        args["as"] = Value::String(speaker);
    }
    world.last_reply = host::send_gm_tool_call(world, 1, "say", &args.to_string()).await;
}

#[when(expr = "{string} says {string} to the session as {string}")]
async fn says_to_the_session_as(world: &mut World, actor: String, text: String, speaker: String) {
    world.pack_files_before = host::read_files(host::find_pack(world));
    let connection = &host::find_player_client(world, &actor).connection;
    let args = serde_json::json!({ "to": "session", "text": text, "as": speaker });
    let id = connection.send("say", args);
    world.last_reply = connection.wait_reply(&id).await;
}

#[then(expr = "that say is refused SCHEMA and nothing was written")]
fn that_say_is_refused(world: &mut World) {
    assert!(
        world.last_reply.contains("\"code\":\"SCHEMA\""),
        "{}",
        world.last_reply
    );
    assert_eq!(
        host::read_files(host::find_pack(world)),
        world.pack_files_before
    );
}

#[then(expr = "{string} reads {string} under the GM's seq")]
async fn reads_under_the_gms_seq(world: &mut World, actor: String, line: String) {
    let result: Value = serde_json::from_str(&world.last_reply)
        .unwrap_or_else(|err| panic!("result json: {err}\n{}", world.last_reply));
    let reply = result["result"]["structuredContent"]["messages"]
        .as_array()
        .and_then(|messages| messages.last())
        .unwrap_or_else(|| panic!("no reply\n{result}"));
    let speech = wait_for_line(world, &actor, 0, &line).await;
    assert_eq!(speech.seq, reply["seq"].as_u64(), "{reply}");
}

/// The first speech after `offset` that `actor`'s client writes as `line`.
pub(super) async fn wait_for_line(
    world: &World,
    actor: &str,
    offset: usize,
    line: &str,
) -> HostMessage {
    let seen = host::find_player_client(world, actor).text();
    wait::until(line, async || {
        let added = support::read_text(seen)
            .get(offset..)
            .unwrap_or_default()
            .to_string();
        let speech = added
            .lines()
            .filter_map(|line| serde_json::from_str::<HostMessage>(line).ok())
            .find(|message| {
                matches!(message.payload, HostPayload::Say(_))
                    && text::render(&message.payload) == line
            });
        speech.ok_or(added)
    })
    .await
}

#[then(expr = "the tape line is from {string}")]
fn the_tape_line_is_from(world: &mut World, from: String) {
    let tape = read_tape_text(world);
    assert!(tape.contains(&format!("\"from\":\"{from}\"")), "{tape}");
}

#[when(expr = "say to aldric is submitted on an empty session saying {string}")]
fn say_to_aldric_on_an_empty_session(world: &mut World, text: String) {
    let pack = host::find_pack(world);
    let opened = spookery_engine::testing::resume(pack);
    world.now_bytes = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    opened
        .say_as_player(
            &spookery_engine::Presence::default(),
            &"rowan".into(),
            &spookery_protocol::Audience::Actor("aldric".into()),
            &text,
        )
        .unwrap_or_else(|err| panic!("speak: {err}"));
}

#[given(expr = "the tape already holds a full 1 MiB of old speech")]
fn the_tape_already_holds_a_full_mib(world: &mut World) {
    let mut lines = String::new();
    for seq in 1.. {
        let mut stored = spookery_engine::tape::emit(&spookery_engine::tape::Line {
            seq,
            from: spookery::protocol::Speaker::Gm,
            from_name: String::new(),
            to: spookery_protocol::Audience::Session,
            recipient_ids: vec!["rowan".to_string()],
            text: format!("old line {seq}"),
            round_index: 0,
            world_time: 0,
        });
        stored.push('\n');
        if lines.len() + stored.len() > 1024 * 1024 {
            break;
        }
        lines.push_str(&stored);
    }
    fs::write(host::find_pack(world).join("state/tape.jsonl"), lines)
        .unwrap_or_else(|err| panic!("write tape: {err}"));
}

#[then(expr = "the tape contains the text {string}")]
fn the_tape_contains(world: &mut World, text: String) {
    let tape = read_tape_text(world);
    assert!(tape.contains(&format!("\"text\":\"{text}\"")), "{tape}");
}

#[then(expr = "the tape line is said to the session")]
fn the_tape_line_is_said_to_the_session(world: &mut World) {
    let tape = read_tape_text(world);
    assert!(tape.contains("\"to\":\"session\""), "{tape}");
}

#[then(expr = "the tape line is said to the {word} {string}")]
fn the_tape_line_is_said_to(world: &mut World, audience: String, id: String) {
    let tape = read_tape_text(world);
    let to = format!("\"to\":{{\"{audience}\":\"{id}\"}}");
    assert!(tape.contains(&to), "{tape}");
}

#[then(expr = "the tape recipients are {string}")]
fn the_tape_recipients_are(world: &mut World, id: String) {
    let tape = read_tape_text(world);
    assert!(
        tape.contains(&format!("\"recipients\":[\"{id}\"]")),
        "{tape}"
    );
}

fn read_tape_text(world: &World) -> String {
    fs::read_to_string(host::find_pack(world).join("state/tape.jsonl"))
        .unwrap_or_else(|err| panic!("read tape: {err}"))
}

#[then(expr = "state_rev is unchanged")]
fn state_rev_is_unchanged(world: &mut World) {
    let claimed_state_rev = host::find_live_mut(world).claimed_state_rev;
    assert_eq!(
        replay_world(host::find_pack(world)).state_rev,
        claimed_state_rev
    );
}

#[then(expr = "save.yaml matches the bytes from before the line")]
fn save_matches_the_bytes_from_before_the_line(world: &mut World) {
    let now = fs::read(host::find_pack(world).join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    assert_eq!(now, world.now_bytes);
}

#[given(expr = "a docks session with {string} claimed")]
async fn a_docks_session_with_one_claimed(world: &mut World, actor: String) {
    let pack = copy_pack("docks", "speech");
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, &actor).await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with {string} and {string} claimed")]
async fn a_docks_session_with_two_claimed(world: &mut World, first: String, second: String) {
    let pack = copy_pack("docks", "speech");
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, &first).await;
    host::claim_actor(world, &pack, &second).await;
    world.pack = Some(pack);
}

#[given(expr = "the GM has said {int} numbered lines to {string}")]
async fn the_gm_has_said_numbered_lines(world: &mut World, count: usize, actor: String) {
    say_lines(world, &actor, count).await;
}

#[given(expr = "the GM has said {int} lines to {string} and then {int} lines to {string}")]
async fn the_gm_has_said_lines_then_more(
    world: &mut World,
    first_count: usize,
    first: String,
    second_count: usize,
    second: String,
) {
    say_lines(world, &first, first_count).await;
    world.said_lines = say_lines(world, &second, second_count).await;
}

#[when(expr = "{string} leaves and claims again")]
async fn leaves_and_claims_again(world: &mut World, actor: String) {
    host::release_actor(world, &actor).await;
    host::wait_presence(world, &format!("{actor} gone"), |_, actors| {
        !actors.contains(&actor)
    })
    .await;
    host::find_live_mut(world)
        .players
        .retain(|player| player.actor_id != actor);
    let pack = host::find_pack(world).to_path_buf();
    host::claim_actor(world, &pack, &actor).await;
}

#[then(expr = "the replayed lines are {string} through {string}, in order")]
fn the_replayed_lines_are(world: &mut World, start: String, end: String) {
    let start = parse_line_index(&start);
    let end = parse_line_index(&end);
    let expected: Vec<String> = (start..=end).map(|index| format!("line{index}")).collect();
    let actor = find_latest_actor(world);
    assert_eq!(list_replayed_texts(world, &actor), expected);
}

#[then(expr = "the replayed lines ride in the claim's reply")]
fn the_replayed_lines_ride_in_the_claims_reply(world: &mut World) {
    let actor = find_latest_actor(world);
    let claimed = find_last_claimed(world, &actor);
    assert!(claimed.get("reply_to").is_some(), "{claimed}");
    let live_speech = host::read_actor_text(world, &actor)
        .lines()
        .filter(|line| line.contains("\"kind\":\"say\""))
        .count();
    assert_eq!(live_speech, 0, "{}", host::read_actor_text(world, &actor));
}

#[then(expr = "the newest replayed line is {string}")]
fn the_newest_replayed_line_is(world: &mut World, text: String) {
    let actor = find_latest_actor(world);
    assert_eq!(list_replayed_texts(world, &actor).last(), Some(&text));
}

#[then(expr = "{string} gets exactly those {int} lines, in order")]
fn gets_exactly_those_lines(world: &mut World, actor: String, count: usize) {
    assert_eq!(world.said_lines.len(), count, "{:?}", world.said_lines);
    assert_eq!(list_replayed_texts(world, &actor), world.said_lines);
}

async fn say_lines(world: &mut World, actor: &str, count: usize) -> Vec<String> {
    if host::find_live_mut(world).gm.is_none() {
        host::claim_gm(world).await;
    }
    let mut texts = Vec::with_capacity(count);
    for index in 0..count {
        let text = format!("line{index}");
        let args = format!(r#"{{"to":{{"actor":"{actor}"}},"text":"{text}"}}"#);
        let payload = host::call_gm_tool(world, "say", &args).await;
        let addressed = payload
            .get("recipients")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(actor)));
        assert!(
            addressed,
            "say {text} was not addressed to {actor}: {payload}"
        );
        texts.push(text);
    }
    texts
}

fn find_latest_actor(world: &mut World) -> String {
    host::find_live_mut(world)
        .players
        .last()
        .unwrap_or_else(|| panic!("no claimed PC"))
        .actor_id
        .clone()
}

fn list_replayed_texts(world: &World, actor: &str) -> Vec<String> {
    read_scrollback(world, actor)
        .iter()
        .map(|speech| {
            speech
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("speech text\n{speech}"))
                .to_string()
        })
        .collect()
}

/// The speech the actor's last claim replayed.
fn read_scrollback(world: &World, actor: &str) -> Vec<Value> {
    let claimed = find_last_claimed(world, actor);
    claimed["payload"]["scrollback"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The actor's last `claimed` message.
fn find_last_claimed(world: &World, actor: &str) -> Value {
    host::read_actor_text(world, actor)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .rfind(|message| message["payload"]["kind"] == "claimed")
        .unwrap_or_else(|| panic!("{actor} has no claimed message"))
}

fn parse_line_index(text: &str) -> usize {
    text.strip_prefix("line")
        .and_then(|rest| rest.parse().ok())
        .unwrap_or_else(|| panic!("{text} is not a numbered line"))
}
