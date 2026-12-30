use serde_json::{json, Value};

use super::{advance, find_live, find_live_mut, wait, Connection};
use crate::support;
use crate::World;

/// The messages a second the game port takes from one connection once its burst is spent.
pub(crate) const MESSAGES_PER_SECOND: usize = 5;

/// Connects a GM, which takes the free GM claim, and keeps the token its login carries. It then
/// reads `status`, because the host closes a connection that sends no message.
pub(crate) async fn claim_gm(world: &mut World) {
    let (gm, first_line) = open_gm(world).await;
    let login = parse_message(&first_line);
    world.gm_claim_token = login["payload"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("no GM claim\n{login}"))
        .to_string();
    let id = gm.send("status", json!({}));
    gm.wait_reply(&id).await;
    find_live_mut(world).gm = Some(gm);
}

/// Opens `/gm` on the game port. Returns the connection and its first line: its login, or why
/// the host refused it.
pub(crate) async fn open_gm(world: &World) -> (Connection, String) {
    let connection = Connection::open(find_live(world).game_port, "gm").await;
    let text = wait::text_after(&connection.text, 0, "\n").await;
    let first_line = text.lines().next().unwrap_or_default().to_string();
    (connection, first_line)
}

pub(crate) fn find_gm(world: &World) -> &Connection {
    find_live(world)
        .gm
        .as_ref()
        .unwrap_or_else(|| panic!("no GM is connected"))
}

/// Sends one GM command with `args`, a JSON object. Returns the lines the GM got since, up to
/// the reply, which is the last.
pub(crate) async fn send_gm_command(world: &World, command: &str, args: &str) -> String {
    let gm = find_gm(world);
    let args = serde_json::from_str(args).unwrap_or_else(|err| panic!("{err}: {args}"));
    let offset = gm.text_offset();
    let id = gm.send(command, args);
    let reply = gm.wait_reply(&id).await;
    let text = support::read_text(&gm.text);
    let reply_start = text.rfind(&reply).unwrap_or_else(|| panic!("{text}"));
    text[offset..reply_start + reply.len()].to_string()
}

/// The GM says each of `texts` to `to`, and the paused clock of a host in this process moves on
/// a second after each `MESSAGES_PER_SECOND`. Returns the payload of each reply.
pub(crate) async fn say_lines_as_gm(world: &World, to: &Value, texts: &[String]) -> Vec<Value> {
    let mut replies = Vec::with_capacity(texts.len());
    for batch in texts.chunks(MESSAGES_PER_SECOND) {
        for text in batch {
            let args = json!({ "to": to, "text": text }).to_string();
            let speech = read_reply(&send_gm_command(world, "say", &args).await);
            assert_eq!(speech["kind"], "say", "{speech}");
            replies.push(speech);
        }
        advance(world, std::time::Duration::from_secs(1)).await;
    }
    replies
}

/// Every line the GM got, its login first.
pub(crate) fn read_gm_text(world: &World) -> String {
    support::read_text(&find_gm(world).text)
}

/// Waits until the GM text contains `pattern`, and returns that text.
pub(crate) async fn wait_gm_text(world: &World, pattern: &str) -> String {
    wait::text_after(&find_gm(world).text, 0, pattern).await
}

/// Sends `release`, closes the connection, and returns the reply.
pub(crate) async fn release_gm(world: &mut World) -> String {
    let text = send_gm_command(world, "release", "{}").await;
    assert_eq!(read_reply(&text)["kind"], "released", "{text}");
    let live = find_live_mut(world);
    live.gm_probe = false;
    if let Some(gm) = live.gm.take() {
        gm.close().await;
    }
    text
}

pub(crate) async fn release_probe_gm(world: &mut World) {
    if find_live(world).gm_probe {
        let _ = release_gm(world).await;
    }
}

/// How many players the GM's `status` says are present, and their actor ids.
pub(crate) async fn read_presence(world: &mut World) -> (u32, Vec<String>) {
    let status = read_status(world).await;
    let player_count = status["presence"]["players"]
        .as_u64()
        .unwrap_or_else(|| panic!("players\n{status}")) as u32;
    let actor_ids =
        list_actors_present(&status).unwrap_or_else(|| panic!("no actors_present\n{status}"));
    (player_count, actor_ids)
}

/// The payload of the GM's `status`. Without a GM it connects one to ask.
pub(crate) async fn read_status(world: &mut World) -> Value {
    if find_live(world).gm.is_none() {
        claim_gm(world).await;
        find_live_mut(world).gm_probe = true;
    }
    read_reply(&send_gm_command(world, "status", "{}").await)
}

/// The payload of the reply that ends `text`.
pub(crate) fn read_reply(text: &str) -> Value {
    let reply = text.lines().last().unwrap_or_default();
    parse_message(reply)["payload"].clone()
}

/// The message on each line of `text`.
pub(crate) fn parse_messages(text: &str) -> Vec<Value> {
    text.lines().map(parse_message).collect()
}

pub(crate) fn parse_message(line: &str) -> Value {
    serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}\n{line}"))
}

pub(crate) async fn wait_players(world: &mut World, expected: usize) {
    wait_presence(world, &format!("players {expected}"), |actor_ids| {
        actor_ids.len() == expected
    })
    .await;
}

/// Reads `status`, then waits until the newest presence the host told the GM passes `done`.
/// `label` names it in the panic.
pub(crate) async fn wait_presence(
    world: &mut World,
    label: &str,
    done: impl Fn(&[String]) -> bool,
) {
    read_status(world).await;
    wait::until(label, async || {
        let text = read_gm_text(world);
        let newest = parse_messages(&text)
            .iter()
            .rev()
            .find_map(|message| list_actors_present(&message["payload"]));
        if newest.is_some_and(|actor_ids| done(&actor_ids)) {
            Ok(())
        } else {
            Err(text)
        }
    })
    .await;
}

/// The `actors_present` of a `status` or `presence` payload.
fn list_actors_present(payload: &Value) -> Option<Vec<String>> {
    let actor_ids = match payload["kind"].as_str()? {
        "status" => &payload["presence"]["actors_present"],
        "presence" => &payload["actors_present"],
        _ => return None,
    };
    serde_json::from_value(actor_ids.clone()).ok()
}
