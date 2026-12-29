use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use cucumber::{then, when};
use serde_json::{json, Value};
use spookery_engine::testing::journal::list_round_keys;
use tungstenite::Message;

use spookery::protocol::{Audience, HostMessage, HostPayload, Speaker, Speech};

use crate::support;
use crate::World;

use super::host::{self, wait};

const MIB: usize = 1024 * 1024;
const SAY_TEXT_BYTES: usize = 4 * 1024;

/// A message past 8 KiB is `LINE_TOO_LONG`.
const CLIENT_MESSAGE_CAP_BYTES: usize = 8 * 1024;
/// A connection that sends nothing for 10 seconds closes.
const FIRST_MESSAGE_TIMEOUT: Duration = Duration::from_secs(10);
/// A connection may burst to 10 messages. A player's claim spent one.
const BURST: usize = 10;
/// Then it may send 5 messages a second: one per 200 ms.
const REFILL: Duration = Duration::from_millis(200);
/// Each connection's outbound queue holds at most 512 messages.
const OUTBOUND_MESSAGE_CAP: usize = 512;
/// And at most 64 KiB.
const OUTBOUND_CAP_BYTES: usize = 64 * 1024;
/// The window this test asks for: the stopped reader's receive buffer, and
/// the send buffer it budgets for the host's side of that socket.
const WINDOW_BYTES: usize = 8 * 1024;

#[when(expr = "the player sends a message over the cap")]
async fn the_player_sends_a_message_over_the_cap(world: &mut World) {
    let player = host::find_player_client(world, "rowan");
    let offset = player.connection.text_offset();
    let long = json!({ "id": "long", "payload": { "kind": "wait" }, "pad": "a".repeat(CLIENT_MESSAGE_CAP_BYTES) });
    player.connection.send_raw(Message::text(long.to_string()));
    world.player_text_since_offset =
        host::wait_player_from(world, offset, "\"code\":\"LINE_TOO_LONG\"").await;
}

#[when(expr = "a socket sends a 1 MiB message")]
async fn a_socket_sends_a_mebibyte_message(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::serve_in_process(world, &pack).await;
    let connection = host::Connection::open(host::find_live_mut(world).game_port, "player").await;
    let _ = connection.try_send_raw(Message::text("a".repeat(MIB)));
    connection.wait_closed().await;
    world.player_text_since_offset = support::read_text(&connection.text);
}

#[then(expr = "the socket was closed without a reply")]
fn the_socket_was_closed_without_a_reply(world: &mut World) {
    assert!(
        !world.player_text_since_offset.contains("\"reply_to\""),
        "{}",
        world.player_text_since_offset
    );
}

#[when(expr = "the player sends a binary message")]
async fn the_player_sends_a_binary_message(world: &mut World) {
    let player = host::find_player_client(world, "rowan");
    let offset = player.connection.text_offset();
    player.connection.send_raw(Message::binary(vec![0xff]));
    world.player_text_since_offset =
        host::wait_player_from(world, offset, "\"code\":\"SCHEMA\"").await;
}

#[then(expr = "the player can wait")]
async fn the_player_can_wait(world: &mut World) {
    host::run_player_line(world, "wait").await;
}

#[when(expr = "a socket connects and sends nothing")]
async fn a_socket_connects_and_sends_nothing(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::serve_in_process(world, &pack).await;
    let connection = host::Connection::open(host::find_live_mut(world).game_port, "player").await;
    wait::text_after(&connection.text, 0, "\"kind\":\"login\"").await;
    host::advance(world, FIRST_MESSAGE_TIMEOUT).await;
    connection.wait_closed().await;
    world.silent_closed = true;
}

#[then(expr = "the socket is closed")]
fn the_socket_is_closed(world: &mut World) {
    assert!(world.silent_closed);
}

#[when(expr = "one player sends 200 lines as fast as it can")]
async fn one_player_sends_200_lines(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::serve_in_process(world, &pack).await;
    host::claim_actor(world, &pack, "rowan").await;
    host::claim_actor(world, &pack, "harbormouse").await;
    for (actor_id, count) in [("harbormouse", 1), ("rowan", 200)] {
        let player = host::find_player_client(world, actor_id);
        for _ in 0..count {
            player.connection.send("wait", json!({}));
        }
    }
    wait_answer_count(world, "harbormouse", 1).await;
    wait_answer_count(world, "rowan", BURST - 1).await;
    host::settle(world).await;
    world.flood_paced = count_answers(world, "rowan");
    host::advance(world, REFILL).await;
    wait_answer_count(world, "rowan", BURST).await;
    host::settle(world).await;
    world.flood_refilled = count_answers(world, "rowan");
}

/// How many of `actor_id`'s waits the host has answered. It queues the first and refuses the rest,
/// which name the same verb in the same round.
fn count_answers(world: &World, actor_id: &str) -> usize {
    let text = host::read_actor_text(world, actor_id);
    text.matches("\"kind\":\"queued\"").count() + text.matches("\"kind\":\"refused\"").count()
}

async fn wait_answer_count(world: &World, actor_id: &str, count: usize) {
    wait::until(&format!("{count} answers to {actor_id}"), async || {
        let answer_count = count_answers(world, actor_id);
        if answer_count >= count {
            Ok(())
        } else {
            Err(answer_count)
        }
    })
    .await;
}

#[then(expr = "the answered lines stay within the rate allowance")]
fn answered_lines_stay_within_the_allowance(world: &mut World) {
    assert_eq!(
        [world.flood_paced, world.flood_refilled],
        [BURST - 1, BURST]
    );
}

#[then(expr = "the next heartbeat runs both players' waits")]
async fn the_next_heartbeat_runs_both_players_waits(world: &mut World) {
    host::run_heartbeat(world).await;
    let pack = host::find_pack(world);
    let round_keys = list_round_keys(pack);
    let mut actor_ids = list_player_waits(pack, &round_keys[0]);
    actor_ids.dedup();
    actor_ids.sort();
    assert_eq!(actor_ids, ["harbormouse", "rowan"]);
}

/// The actors whose player `wait` is in that round.
fn list_player_waits(pack: &Path, key: &str) -> Vec<String> {
    let text = spookery_engine::testing::journal::read_line_text(pack, key)
        .unwrap_or_else(|err| panic!("read {key}: {}", err.detail));
    let line: Value =
        serde_json::from_str(text.trim_end()).unwrap_or_else(|err| panic!("{key}: {err}"));
    let rounds = line["rounds"]
        .as_array()
        .unwrap_or_else(|| panic!("rounds"));
    rounds.last().unwrap_or_else(|| panic!("no round"))["intents"]
        .as_array()
        .unwrap_or_else(|| panic!("intents"))
        .iter()
        .filter(|intent| intent["verb"] == "wait" && intent["source"] == "player")
        .map(|intent| {
            intent["actor"]
                .as_str()
                .unwrap_or_else(|| panic!("actor"))
                .to_string()
        })
        .collect()
}

#[when(expr = "one player stops reading and the GM says many lines")]
async fn one_player_stops_reading(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::serve_in_process(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    let port = host::find_live_mut(world).game_port;
    let (stream, recv_buffer_bytes) = connect_small_window(port);
    let send_buffer_bytes = measure_granted_send_buffer_bytes(WINDOW_BYTES);
    let quiet = host::Connection::from_stream(stream, port, "player", false);
    quiet.send("claim", json!({ "actor": "rowan" }));
    host::wait_presence(world, "rowan claimed", |present| {
        present.iter().any(|actor| actor == "rowan")
    })
    .await;
    host::find_live_mut(world).players.push(host::PlayerClient {
        actor_id: "rowan".to_string(),
        connection: quiet,
    });
    let say = "n".repeat(SAY_TEXT_BYTES);
    let message_bytes = HostMessage {
        id: None,
        seq: Some(u64::from(u32::MAX)),
        reply_to: None,
        payload: HostPayload::Say(Speech {
            from: Speaker::Gm,
            from_name: String::new(),
            to: Audience::Session,
            recipient_ids: Vec::new(),
            text: say.clone(),
        }),
    }
    .to_text()
    .len();
    let queue_bytes = OUTBOUND_CAP_BYTES.min(OUTBOUND_MESSAGE_CAP.saturating_mul(message_bytes));
    let margin_bytes = recv_buffer_bytes.max(send_buffer_bytes).max(message_bytes);
    let budget_bytes = recv_buffer_bytes
        .saturating_add(send_buffer_bytes)
        .saturating_add(queue_bytes)
        .saturating_add(margin_bytes);
    let mut sent_bytes = 0usize;
    while is_open(host::find_player_client(world, "rowan")) {
        assert!(
            sent_bytes <= budget_bytes,
            "rowan still connected after {sent_bytes} bytes (recv {recv_buffer_bytes}, send {send_buffer_bytes}, message {message_bytes}, queue {queue_bytes}, budget {budget_bytes})\n{}",
            host::read_stdout(world)
        );
        host::say_lines_as_gm(world, &json!("session"), std::slice::from_ref(&say)).await;
        sent_bytes = sent_bytes.saturating_add(message_bytes);
    }
    world.player_text_since_offset =
        host::wait_actor_from(world, "harbormouse", 0, "\"kind\":\"say\"").await;
}

/// A pong the host ignores, so writing it only tests the connection.
fn is_open(player: &host::PlayerClient) -> bool {
    player
        .connection
        .try_send_raw(Message::Pong(Default::default()))
        .is_ok()
}

#[then(expr = "that player is disconnected and still holds its PC")]
async fn that_player_is_disconnected(world: &mut World) {
    assert!(!is_open(host::find_player_client(world, "rowan")));
    let (_, present) = host::read_presence(world).await;
    assert!(present.iter().any(|actor| actor == "rowan"), "{present:?}");
    assert!(
        present.iter().any(|actor| actor == "harbormouse"),
        "{present:?}"
    );
    host::release_probe_gm(world).await;
}

#[then(expr = "the other player keeps receiving messages")]
fn the_other_player_keeps_receiving_messages(world: &mut World) {
    assert!(
        world.player_text_since_offset.contains("\"kind\":\"say\""),
        "{}",
        world.player_text_since_offset
    );
}

fn connect_small_window(port: u16) -> (TcpStream, usize) {
    let socket = socket2::Socket::new(
        socket2::Domain::IPV4,
        socket2::Type::STREAM,
        Some(socket2::Protocol::TCP),
    )
    .unwrap_or_else(|err| panic!("socket: {err}"));
    socket
        .set_recv_buffer_size(WINDOW_BYTES)
        .unwrap_or_else(|err| panic!("recv buffer: {err}"));
    let addr: std::net::SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .unwrap_or_else(|err| panic!("addr: {err}"));
    socket
        .connect(&addr.into())
        .unwrap_or_else(|err| panic!("connect 127.0.0.1:{port}: {err}"));
    let size = socket
        .recv_buffer_size()
        .unwrap_or_else(|err| panic!("recv buffer size: {err}"));
    (socket.into(), size)
}

/// What this OS grants for the send buffer the game port requests.
/// Set after accept, which is when the listener sets it.
fn measure_granted_send_buffer_bytes(requested_bytes: usize) -> usize {
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|err| panic!("bind: {err}"));
    let addr = listener
        .local_addr()
        .unwrap_or_else(|err| panic!("addr: {err}"));
    let client = std::thread::spawn(move || TcpStream::connect(addr));
    let (accepted, _) = listener
        .accept()
        .unwrap_or_else(|err| panic!("accept: {err}"));
    let socket = socket2::SockRef::from(&accepted);
    let _ = socket.set_send_buffer_size(requested_bytes);
    let size = socket
        .send_buffer_size()
        .unwrap_or_else(|err| panic!("send buffer size: {err}"));
    drop(accepted);
    drop(listener);
    let _ = client.join();
    size
}
