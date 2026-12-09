//! The game port's WebSocket envelope: the hello, numbered replies, and a GM session over it.

use cucumber::{then, when};
use serde_json::{json, Value};
use tungstenite::Message;

use crate::support;
use crate::World;

use super::host::{self, wait};

#[when(expr = "a player connects to the game port")]
async fn a_player_connects_to_the_game_port(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    let connection = host::Connection::open(host::find_live_mut(world).game_port, "player").await;
    wait::text_after(&connection.text, 0, "\"kind\":\"hello\"").await;
    world.last_reply = support::read_text(&connection.text);
    host::find_live_mut(world).unclaimed = Some(connection);
}

#[then(regex = r"^the hello lists the version and the commands (.+)$")]
fn the_hello_lists_the_version_and_the_commands(world: &mut World, commands: String) {
    let hello = parse_messages(&world.last_reply)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no hello\n{}", world.last_reply));
    let payload = &hello["payload"];
    assert_eq!(payload["kind"], "hello", "{hello}");
    assert_eq!(payload["version"], spookery::protocol::VERSION, "{hello}");
    assert!(hello.get("seq").is_none(), "{hello}");
    let listed = payload["commands"]
        .as_array()
        .unwrap_or_else(|| panic!("no commands\n{hello}"));
    for command in commands.split(", ") {
        assert!(
            listed.iter().any(|known| known == command),
            "{command}\n{hello}"
        );
    }
}

#[when(regex = r"^it sends (\{.+\})$")]
fn it_sends(world: &mut World, text: String) {
    let offset = expect_unclaimed_connection(world).text_offset();
    expect_unclaimed_connection(world).send_raw(Message::text(text));
    world.player_text_offset = offset;
}

#[then(regex = r"^it gets (\{.+\})$")]
async fn it_gets(world: &mut World, text: String) {
    let want: Value = serde_json::from_str(&text).unwrap_or_else(|err| panic!("{err}: {text}"));
    let connection = expect_unclaimed_connection(world);
    let got = wait::text_after(&connection.text, world.player_text_offset, "\n").await;
    let got: Value = serde_json::from_str(got.lines().next().unwrap_or_default())
        .unwrap_or_else(|err| panic!("{err}: {got}"));
    assert_eq!(got, want);
}

#[when(expr = "a GM connects on the game port")]
async fn a_gm_connects_on_the_game_port(world: &mut World) {
    let connection = host::Connection::open(host::find_live_mut(world).game_port, "gm").await;
    wait::text_after(&connection.text, 0, "\"kind\":\"hello\"").await;
    host::find_live_mut(world).ws_gm = Some(connection);
}

#[when(expr = "a second GM connects on the game port")]
async fn a_second_gm_connects(world: &mut World) {
    let connection = host::Connection::open(host::find_live_mut(world).game_port, "gm").await;
    world.last_reply = wait::text_after(&connection.text, 0, "\"kind\":\"refused\"").await;
    connection.wait_closed().await;
}

#[then(expr = "the WebSocket GM hears the wait queued under the player's reply seq")]
async fn the_gm_hears_the_wait_queued(world: &mut World) {
    let queued = |text: &str| {
        parse_messages(text)
            .into_iter()
            .find(|message| message["payload"]["kind"] == "queued")
    };
    let player = queued(&host::read_player_text(world))
        .unwrap_or_else(|| panic!("no queued reply\n{}", host::read_player_text(world)));
    assert!(player.get("reply_to").is_some(), "{player}");
    let gm = expect_gm_connection(world);
    let heard = wait::text_after(&gm.text, 0, "\"kind\":\"queued\"").await;
    let heard = queued(&heard).unwrap_or_else(|| panic!("{heard}"));
    assert_eq!(heard["payload"]["actor"], "rowan", "{heard}");
    assert_eq!(heard["seq"], player["seq"], "{heard}\n{player}");
    assert!(heard.get("reply_to").is_none(), "{heard}");
}

#[when(expr = "the WebSocket GM commits")]
async fn the_gm_commits_on_the_game_port(world: &mut World) {
    world.last_reply = send_gm_command(world, "commit", json!({ "include_round": true })).await;
}

#[then(expr = "the WebSocket GM gets the round and then the commit reply")]
fn the_gm_gets_the_round_then_the_reply(world: &mut World) {
    let reply: Value = serde_json::from_str(&world.last_reply).unwrap();
    assert_eq!(reply["payload"]["kind"], "committed", "{reply}");
    let round = parse_messages(&support::read_text(&expect_gm_connection(world).text))
        .into_iter()
        .find(|message| message["payload"]["kind"] == "round")
        .unwrap_or_else(|| panic!("no round before the reply"));
    assert!(
        round["seq"].as_u64() < reply["seq"].as_u64(),
        "{round}\n{reply}"
    );
    world.player_text_since_offset = round.to_string();
}

#[then(expr = "the player hears that round under the same seq")]
async fn the_player_hears_that_round(world: &mut World) {
    let round: Value = serde_json::from_str(&world.player_text_since_offset).unwrap();
    let heard = host::wait_player_from(world, world.player_text_offset, "\"kind\":\"round\"").await;
    let heard = parse_messages(&heard)
        .into_iter()
        .find(|message| message["payload"]["kind"] == "round")
        .unwrap_or_else(|| panic!("{heard}"));
    assert_eq!(heard, round);
}

#[when(expr = "the WebSocket GM says {string}")]
async fn the_gm_says_on_the_game_port(world: &mut World, text: String) {
    world.last_reply =
        send_gm_command(world, "say", json!({ "to": "session", "text": text })).await;
}

#[then(expr = "the WebSocket GM's reply is its own speech")]
fn the_gm_reply_is_its_own_speech(world: &mut World) {
    let reply: Value = serde_json::from_str(&world.last_reply).unwrap();
    assert_eq!(reply["payload"]["kind"], "say", "{reply}");
    assert_eq!(reply["payload"]["from"], "gm", "{reply}");
    assert_eq!(reply["payload"]["recipients"], json!(["rowan"]), "{reply}");
}

#[then(expr = "the player hears the GM say {string}")]
async fn the_player_hears_the_gm_say(world: &mut World, text: String) {
    let heard = host::wait_player_from(
        world,
        world.player_text_offset,
        &format!("\"text\":\"{text}\""),
    )
    .await;
    let said = parse_messages(&heard).into_iter().any(|message| {
        let payload = &message["payload"];
        payload["kind"] == "say" && payload["from"] == "gm" && payload["text"] == text
    });
    assert!(said, "{heard}");
}

#[when(expr = "the WebSocket GM releases the claim")]
async fn the_gm_releases_the_claim(world: &mut World) {
    world.last_reply = send_gm_command(world, "release", json!({})).await;
}

#[then(expr = "the WebSocket GM is told the role is free")]
async fn the_gm_is_told_the_role_is_free(world: &mut World) {
    let reply: Value = serde_json::from_str(&world.last_reply).unwrap();
    assert_eq!(reply["payload"]["kind"], "released", "{reply}");
    let refused = send_gm_command(world, "status", json!({})).await;
    assert!(refused.contains("\"code\":\"NOT_IN_SPEC\""), "{refused}");
}

#[then(expr = "every message the WebSocket GM got after the hello has a larger seq")]
fn every_gm_message_has_a_larger_seq(world: &mut World) {
    let text = support::read_text(&expect_gm_connection(world).text);
    let seqs: Vec<u64> = parse_messages(&text)
        .iter()
        .skip(1)
        .map(|message| {
            message["seq"]
                .as_u64()
                .unwrap_or_else(|| panic!("no seq\n{message}"))
        })
        .collect();
    assert!(seqs.windows(2).all(|pair| pair[0] < pair[1]), "{text}");
}

/// Sends one GM command and returns its reply line.
async fn send_gm_command(world: &World, command: &str, args: Value) -> String {
    let gm = expect_gm_connection(world);
    let id = gm.send(command, args);
    gm.wait_reply(&id).await
}

fn expect_gm_connection(world: &World) -> &host::Connection {
    world
        .live
        .as_ref()
        .and_then(|live| live.ws_gm.as_ref())
        .unwrap_or_else(|| panic!("no GM on the game port"))
}

fn expect_unclaimed_connection(world: &World) -> &host::Connection {
    world
        .live
        .as_ref()
        .and_then(|live| live.unclaimed.as_ref())
        .unwrap_or_else(|| panic!("no WebSocket connection"))
}

fn parse_messages(text: &str) -> Vec<Value> {
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}
