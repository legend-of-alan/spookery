//! `crates/protocol/sessions/recorded.jsonl`, a session recorded against this wire version,
//! replayed against this build. Each line is one message a connection sent or got. A
//! connection's id is its endpoint, `gm` or `player:<actor>`, and it connects at its first
//! line. The connections send theirs in order, each after the reply to the one before, and
//! every message a connection got must still reach it. The next heartbeat runs right after each
//! verb a player queued.

use std::path::PathBuf;

use cucumber::{given, then, when};
use serde_json::{json, Value};
use tungstenite::Message;

use crate::support::{self, copy_pack};
use crate::World;

use super::host::{self, wait};

#[given(expr = "a session recorded against this wire version")]
fn a_session_at_this_wire_version(world: &mut World) {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../protocol/sessions/recorded.jsonl");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    world.recorded = parse_lines(&text);
}

/// Replays the sends and writes this build's own recording of the session to a fresh dir.
#[when(expr = "CI replays it against this build")]
async fn ci_replays_it(world: &mut World) {
    let pack = copy_pack("docks", "recorded-session");
    host::serve_in_process(world, &pack).await;
    world.pack = Some(pack);
    let port = host::find_live_mut(world).game_port;
    let mut connections: Vec<(String, host::Connection)> = Vec::new();
    let mut read_offsets = Vec::new();
    let mut own_recording = String::new();
    for line in &world.recorded {
        let connection_id = line["connection"]
            .as_str()
            .unwrap_or_else(|| panic!("no connection\n{line}"));
        if !connections.iter().any(|(id, _)| id == connection_id) {
            let endpoint = connection_id.split(':').next().unwrap_or(connection_id);
            let connection = host::Connection::open(port, endpoint).await;
            wait::text_after(&connection.text, 0, "\n").await;
            connections.push((connection_id.to_string(), connection));
            read_offsets.push(0);
        }
        let Some(message) = line.get("send") else {
            continue;
        };
        let connection_index = connections
            .iter()
            .position(|(id, _)| id == connection_id)
            .unwrap();
        let id = message["id"]
            .as_str()
            .unwrap_or_else(|| panic!("a send has no id\n{line}"));
        connections[connection_index]
            .1
            .send_raw(Message::text(message.to_string()));
        own_recording.push_str(&format!(
            "{}\n",
            json!({"connection": connection_id, "send": message})
        ));
        let connection = &connections[connection_index].1;
        let reply = host::parse_message(&connection.wait_reply(id).await);
        if connection_id != "gm" && reply["payload"]["kind"] == "queued" {
            host::run_heartbeat(world).await;
            for ((_, connection), offset) in connections.iter().zip(&read_offsets) {
                wait::text_after(&connection.text, *offset, "\"kind\":\"round\"").await;
            }
            let offset = read_offsets[connection_index];
            wait::text_after(&connection.text, offset, "\"kind\":\"actor_view\"").await;
        }
        for ((connection_id, connection), offset) in connections.iter().zip(&mut read_offsets) {
            let text = support::read_text(&connection.text);
            for got in parse_lines(&text[*offset..]) {
                let got = scrub_tokens(got);
                own_recording.push_str(&format!(
                    "{}\n",
                    json!({"connection": connection_id, "get": got})
                ));
            }
            *offset = text.len();
        }
    }
    world.own_recording_path =
        support::create_fresh_dir("recorded-session").join("spook-recorded-session.jsonl");
    std::fs::write(&world.own_recording_path, own_recording).unwrap_or_else(|err| panic!("{err}"));
    world.replayed = connections;
}

#[then(expr = "every host message the old client knows is unchanged")]
async fn every_known_message_is_unchanged(world: &mut World) {
    for (connection_id, connection) in &world.replayed {
        let want: Vec<Value> = world
            .recorded
            .iter()
            .filter(|line| line["connection"] == connection_id.as_str())
            .filter_map(|line| line.get("get").cloned())
            .collect();
        assert!(
            !want.is_empty(),
            "the recording has no message {connection_id} got"
        );
        wait::until(&format!("every message {connection_id} got"), async || {
            let got = parse_lines(&support::read_text(&connection.text));
            match find_first_lost(&want, &got) {
                None => Ok(()),
                Some(lost) => Err(format!(
                    "{connection_id} no longer gets {lost}\nthis build's session: {}",
                    world.own_recording_path.display()
                )),
            }
        })
        .await;
    }
}

/// The first of `old` that `live` no longer says, in order.
fn find_first_lost<'a>(old: &'a [Value], live: &[Value]) -> Option<&'a Value> {
    let mut live = live.iter();
    old.iter()
        .find(|entry| !live.any(|candidate| keeps_saying(entry, candidate)))
}

/// Whether `live` still says all `old` said: every field with the same value, and every
/// entry of a list in order among its own. `seq` and `token` need only be there, since a new
/// kind moves every later `seq` and each host mints its own tokens.
fn keeps_saying(old: &Value, live: &Value) -> bool {
    match (old, live) {
        (Value::Object(old), Value::Object(live)) => {
            old.iter().all(|(key, value)| match live.get(key) {
                Some(_) if key == "seq" || key == "token" => true,
                Some(live) => keeps_saying(value, live),
                None => false,
            })
        }
        (Value::Array(old), Value::Array(live)) => find_first_lost(old, live).is_none(),
        _ => old == live,
    }
}

/// `payload.token` as `<token>`, so a recording does not change with each host's tokens.
fn scrub_tokens(mut message: Value) -> Value {
    if message["payload"].get("token").is_some() {
        message["payload"]["token"] = json!("<token>");
    }
    message
}

fn parse_lines(text: &str) -> Vec<Value> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}: {line}")))
        .collect()
}
