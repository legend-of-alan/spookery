use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use spookery_engine::testing::replay_world;

use super::{find_live, find_live_mut, run_heartbeat, wait, Connection, Host};
use crate::support;
use crate::World;

pub struct PlayerClient {
    pub actor_id: String,
    pub connection: Connection,
}

impl PlayerClient {
    pub fn text(&self) -> &Arc<Mutex<String>> {
        &self.connection.text
    }
}

pub(crate) async fn claim_rowan(world: &mut World, pack: &Path) {
    claim_actor(world, pack, "rowan").await;
}

pub(crate) async fn claim_actor(world: &mut World, pack: &Path, actor_id: &str) {
    let claimed_state_rev = replay_world(pack).state_rev;
    let live = find_live_mut(world);
    connect_player(live, actor_id).await;
    live.claimed_state_rev = claimed_state_rev;
}

/// Opens a player connection on `host`, claims `actor_id` and keeps the connection.
pub(crate) async fn connect_player(host: &mut Host, actor_id: &str) {
    let connection = connect_actor(host.game_port, actor_id).await;
    host.players.push(PlayerClient {
        actor_id: actor_id.to_string(),
        connection,
    });
}

/// The first player.
pub(crate) fn find_first_player(world: &World) -> &PlayerClient {
    find_live(world)
        .players
        .first()
        .unwrap_or_else(|| panic!("no claimed PC"))
}

pub(crate) fn read_player_text_offset(world: &World) -> usize {
    find_first_player(world).connection.text_offset()
}

pub(crate) fn read_player_text(world: &World) -> String {
    support::read_text(find_first_player(world).text())
}

/// Sends one typed line from the first player and waits for its reply. Returns the
/// text offset before the line and the text added through `pattern`.
pub(crate) async fn send_player_line(
    world: &mut World,
    line: &str,
    pattern: &str,
) -> (usize, String) {
    let actor_id = find_first_player(world).actor_id.clone();
    let offset = read_player_text_offset(world);
    (
        offset,
        send_actor_line(world, &actor_id, line, pattern).await,
    )
}

/// Sends one typed line from the first player and returns the text offset before it.
pub(crate) fn write_player_line(world: &mut World, line: &str) -> usize {
    let actor_id = find_first_player(world).actor_id.clone();
    write_actor_line(world, &actor_id, line)
}

/// The world times of the rounds the first player hears after `offset`, read once a view
/// follows them.
pub(crate) async fn wait_rounds_to_view(world: &World, offset: usize) -> Vec<u64> {
    let text = find_first_player(world).text();
    wait::until("a round and the view after it", async || {
        let added = support::read_text(text)
            .get(offset..)
            .unwrap_or_default()
            .to_string();
        let mut rounds = Vec::new();
        for line in added.lines() {
            let Ok(message) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            match message["payload"]["kind"].as_str() {
                Some("round") => rounds.extend(message["payload"]["world_time"].as_u64()),
                Some("actor_view") if !rounds.is_empty() => return Ok(rounds),
                _ => {}
            }
        }
        Err(added)
    })
    .await
}

pub(crate) async fn wait_player_from(world: &World, offset: usize, pattern: &str) -> String {
    wait::text_after(find_first_player(world).text(), offset, pattern).await
}

pub(crate) async fn wait_actor_from(
    world: &World,
    actor_id: &str,
    offset: usize,
    pattern: &str,
) -> String {
    wait::text_after(find_player_client(world, actor_id).text(), offset, pattern).await
}

/// Waits until a player or the GM hears the round that ends at
/// `world_time`, and returns that line.
pub(crate) async fn wait_round(world: &World, world_time: u64) -> String {
    let tag = format!("\"world_time\":{world_time}");
    let live = find_live(world);
    let texts: Vec<&Arc<Mutex<String>>> = live
        .players
        .iter()
        .map(PlayerClient::text)
        .chain(live.gm.as_ref().map(|gm| &gm.text))
        .collect();
    wait::until(
        &format!("the round at world_time {world_time}"),
        async || {
            let mut seen = String::new();
            for text in &texts {
                let text = support::read_text(text);
                if let Some(line) = text
                    .lines()
                    .find(|line| line.contains("\"kind\":\"round\"") && line.contains(&tag))
                {
                    return Ok(line.to_string());
                }
                seen.push_str(&text);
            }
            Err(seen)
        },
    )
    .await
}

/// The player for `actor_id`.
pub(crate) fn find_player_client<'w>(world: &'w World, actor_id: &str) -> &'w PlayerClient {
    find_live(world)
        .players
        .iter()
        .find(|player| player.actor_id == actor_id)
        .unwrap_or_else(|| panic!("no claim for {actor_id}"))
}

pub(crate) fn read_actor_text(world: &World, actor_id: &str) -> String {
    support::read_text(find_player_client(world, actor_id).text())
}

/// Sends one typed line from `actor_id`, waits for its reply, then for `pattern` after the
/// offset. Returns the text added since the offset.
pub(crate) async fn send_actor_line(
    world: &mut World,
    actor_id: &str,
    line: &str,
    pattern: &str,
) -> String {
    let player = find_player_client(world, actor_id);
    let offset = player.connection.text_offset();
    let (command, args) = parse_command(line);
    let id = player.connection.send(command, args);
    player.connection.wait_reply(&id).await;
    wait_actor_from(world, actor_id, offset, pattern).await
}

/// Sends one typed line from `actor_id` and, unless the host refuses it at once, runs the heartbeat
/// that plays it. Returns the text added since: through the view after the round, or the refusal.
pub(crate) async fn run_actor_line(world: &mut World, actor_id: &str, line: &str) -> String {
    let offset = find_player_client(world, actor_id).connection.text_offset();
    let reply = send_actor_line(world, actor_id, line, "\"reply_to\":").await;
    if reply.contains("\"kind\":\"refused\"") {
        return reply;
    }
    run_heartbeat(world).await;
    let text = find_player_client(world, actor_id).text();
    wait::until("a round and its view, or a refusal", async || {
        let added = support::read_text(text)[offset..].to_string();
        let is_round_run = match added.find("\"kind\":\"round\"") {
            Some(round_at) => added[round_at..].contains("\"kind\":\"actor_view\""),
            None => added.contains("\"kind\":\"refused\""),
        };
        if is_round_run {
            Ok(added)
        } else {
            Err(added)
        }
    })
    .await
}

/// `run_actor_line` for the first player, with the text offset before the line.
pub(crate) async fn run_player_line(world: &mut World, line: &str) -> (usize, String) {
    let actor_id = find_first_player(world).actor_id.clone();
    let offset = read_player_text_offset(world);
    (offset, run_actor_line(world, &actor_id, line).await)
}

/// Sends one typed line from `actor_id` and returns the text offset before it.
pub(crate) fn write_actor_line(world: &mut World, actor_id: &str, line: &str) -> usize {
    let player = find_player_client(world, actor_id);
    let offset = player.connection.text_offset();
    let (command, args) = parse_command(line);
    player.connection.send(command, args);
    offset
}

/// The command a typed line names and its arguments, as `spook play` sends it: `say <text>`
/// speaks to everyone present (`"to": "session"`), and any other first word is a verb with the
/// rest as its target.
fn parse_command(line: &str) -> (&str, Value) {
    match line.split_once(' ') {
        Some(("say", text)) => ("say", json!({ "to": "session", "text": text })),
        Some((command, target)) => (command, json!({ "target": target })),
        None => (line, json!({})),
    }
}

/// Releases the claim and waits until the host has let go of it.
pub(crate) async fn release_actor(world: &mut World, actor_id: &str) {
    let player = find_player_client(world, actor_id);
    let id = player.connection.send("release", json!({}));
    player.connection.wait_reply(&id).await;
}

/// A new player connection claims `actor_id`. Returns the claim's reply line.
pub(crate) async fn claim(world: &World, actor_id: &str) -> String {
    let connection = Connection::open(find_live(world).game_port, "player").await;
    let id = connection.send("claim", json!({ "actor": actor_id }));
    connection.wait_reply(&id).await
}

/// Opens a player connection, claims `actor_id`, and waits for the first view.
async fn connect_actor(port: u16, actor_id: &str) -> Connection {
    let connection = Connection::open(port, "player").await;
    let id = connection.send("claim", json!({ "actor": actor_id }));
    let reply = connection.wait_reply(&id).await;
    assert!(
        reply.contains("\"kind\":\"claimed\""),
        "{actor_id} was not claimed\n{reply}"
    );
    wait::text_after(&connection.text, 0, "\"kind\":\"actor_view\"").await;
    connection
}
