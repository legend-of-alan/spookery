//! Claims: a dropped player holds its PC again with its token and catches up on what it missed,
//! a dropped GM takes the GM claim back the same way, a GM's connection gets the pack in its
//! hello, and a GM releases its claim once.

use std::io::Write;
use std::time::Duration;

use cucumber::{given, then, when};
use serde_json::{json, Value};

use crate::support;
use crate::World;

use super::host::{self, wait, PlayerClient};

/// Opens a player connection and claims Rowan. `claim_token` keeps the token and `last_seq` the
/// `seq` of the view that ends the welcome.
#[given(expr = "a player claimed rowan and got token t1")]
async fn a_player_holds_rowan(world: &mut World) {
    if world.live.is_none() {
        let pack = host::find_pack(world).to_path_buf();
        host::listen(world, &pack).await;
    }
    let connection = host::Connection::open(host::find_live_mut(world).game_port, "player").await;
    let id = connection.send("claim", json!({ "actor": "rowan" }));
    let reply = parse(&connection.wait_reply(&id).await);
    assert_eq!(reply["payload"]["kind"], "claimed", "{reply}");
    let view = wait::text_after(&connection.text, 0, "\"kind\":\"actor_view\"").await;
    let view = parse(view.lines().last().unwrap_or_default());
    world.claim_token = reply["payload"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("no token\n{reply}"))
        .to_string();
    world.last_seq = read_seq(&view);
    world.pc_picked_reply = reply;
    host::find_live_mut(world).players.push(PlayerClient {
        actor_id: "rowan".to_string(),
        connection,
    });
}

#[given(expr = "rowan looks and says {string}")]
async fn rowan_looks_and_says(world: &mut World, text: String) {
    host::send_actor_line(world, "rowan", "look", "\"kind\":\"actor_view\"").await;
    host::send_actor_line(world, "rowan", &format!("say {text}"), "\"kind\":\"say\"").await;
}

/// Serves a docks copy from a host in this process, on a paused clock, and claims the GM.
#[given(expr = "a docks session with a GM, served in this process")]
async fn a_docks_session_with_a_gm_served_in_this_process(world: &mut World) {
    let pack = support::copy_pack("docks", "claim-reconnect");
    world.pack = Some(pack.clone());
    host::serve_in_process(world, &pack).await;
    host::claim_gm(world).await;
}

#[when(expr = "the connection drops without release")]
async fn the_connection_drops_without_release(world: &mut World) {
    close_rowan(world).await;
}

/// Rowan's connection closes, and the host lets go of it.
async fn close_rowan(world: &mut World) {
    let players = &mut host::find_live_mut(world).players;
    let index = players
        .iter()
        .position(|player| player.actor_id == "rowan")
        .unwrap_or_else(|| panic!("no rowan connection"));
    players.remove(index).connection.close().await;
}

#[when(expr = "{int} seconds pass on the host's clock")]
async fn seconds_pass_on_the_hosts_clock(world: &mut World, seconds: u64) {
    host::advance(world, Duration::from_secs(seconds)).await;
}

#[when(expr = "the connection drops without release and {int} host messages pass")]
async fn the_connection_drops_and_messages_pass(world: &mut World, count: usize) {
    the_connection_drops_without_release(world).await;
    if host::find_live_mut(world).gm.is_none() {
        host::claim_gm(world).await;
    }
    for index in 1..=count {
        let args = json!({ "to": "session", "text": format!("line {index}") });
        let speech = host::call_gm_tool(world, "say", &args.to_string()).await;
        assert!(speech.get("code").is_none(), "{speech}");
    }
}

#[when(expr = "the GM commits a round of Aldric's wait")]
async fn the_gm_commits_aldrics_wait(world: &mut World) {
    let wait = r#"{"actor":"aldric","verb":"wait"}"#;
    let queued = host::call_gm_tool(world, "queue", wait).await;
    assert_eq!(queued["kind"], "queued", "{queued}");
    let committed = host::call_gm_tool(world, "commit", r#"{"include_round":true}"#).await;
    assert_eq!(committed["kind"], "committed", "{committed}");
}

#[when(expr = "the player releases rowan")]
async fn the_player_releases_rowan(world: &mut World) {
    host::release_actor(world, "rowan").await;
    close_rowan(world).await;
}

/// A new connection claims by token, after the last `seq` the old one read. The reply
/// goes to `player_text_since_offset`.
#[when(expr = "the player reconnects with token t1")]
async fn the_player_reconnects(world: &mut World) {
    let connection = host::Connection::open(host::find_live_mut(world).game_port, "player").await;
    let args = json!({ "token": world.claim_token, "last_seq": world.last_seq });
    let id = connection.send("claim", args);
    world.player_text_since_offset = connection.wait_reply(&id).await;
    host::find_live_mut(world).players.push(PlayerClient {
        actor_id: "rowan".to_string(),
        connection,
    });
}

#[then(expr = "it holds rowan again and receives the messages after its last seq")]
async fn it_holds_rowan_and_catches_up(world: &mut World) {
    let missed = read_missed_messages(world, false);
    let texts: Vec<String> = (1..=100).map(|index| format!("line {index}")).collect();
    assert_eq!(list_texts(&missed), texts);
    let player = host::find_player_client(world, "rowan");
    let id = player.connection.send("look", json!({}));
    let looked = parse(&player.connection.wait_reply(&id).await);
    assert_eq!(looked["payload"]["kind"], "actor_view", "{looked}");
}

#[then(expr = "the catch-up holds no view and no reply to rowan's own commands")]
fn the_catch_up_holds_no_view_or_reply(world: &mut World) {
    let missed = read_missed_messages(world, false);
    assert!(
        missed
            .iter()
            .any(|message| message["payload"]["kind"] == "round"),
        "{missed:?}"
    );
    for message in &missed {
        assert_ne!(message["payload"]["kind"], "actor_view", "{missed:?}");
        assert!(message.get("reply_to").is_none(), "{missed:?}");
    }
}

/// The pick and the claim by token each name the round and tick the host was at then.
#[then(
    expr = "the pick said round {int} at tick {int} and the token claim round {int} at tick {int}"
)]
fn each_answer_said_the_round_and_tick(
    world: &mut World,
    pc_picked_round: u64,
    pc_picked_tick: u64,
    token_round: u64,
    token_tick: u64,
) {
    let replies = [
        (&world.pc_picked_reply, pc_picked_round, pc_picked_tick),
        (
            &parse(&world.player_text_since_offset),
            token_round,
            token_tick,
        ),
    ];
    for (reply, round_index, world_time) in replies {
        assert_eq!(reply["payload"]["round_index"], round_index, "{reply}");
        assert_eq!(reply["payload"]["world_time"], world_time, "{reply}");
    }
}

#[then(expr = "it holds rowan again with a gap and the newest 256 messages")]
fn it_holds_rowan_with_a_gap(world: &mut World) {
    let missed = read_missed_messages(world, true);
    let texts: Vec<String> = (45..=300).map(|index| format!("line {index}")).collect();
    assert_eq!(list_texts(&missed), texts);
}

#[then(expr = "a GM intent for rowan is refused while it is held")]
async fn a_gm_intent_for_rowan_is_refused(world: &mut World) {
    assert_eq!(queue_rowan_wait(world).await["code"], "ACTOR_MISMATCH");
}

#[then(expr = "a GM intent for rowan is accepted")]
async fn a_gm_intent_for_rowan_is_accepted(world: &mut World) {
    let queued = queue_rowan_wait(world).await;
    assert_eq!(queued["kind"], "queued", "{queued}");
}

#[then(expr = "another player's claim on rowan is refused with {string}")]
async fn a_second_player_is_refused(world: &mut World, code: String) {
    let reply = parse(&host::claim(world, "rowan").await);
    assert_eq!(reply["payload"]["code"], code.as_str(), "{reply}");
}

#[then(expr = "the GM heard a presence without rowan")]
async fn the_gm_heard_a_presence_without_rowan(world: &mut World) {
    wait::until("a presence without rowan", async || {
        host::send_gm_tool_call(world, 1, "status", "{}").await;
        let text = host::drain_gm_text(world);
        let presence = host::read_result_messages(&text)
            .into_iter()
            .rfind(|message| message["payload"]["kind"] == "presence");
        match presence {
            Some(presence) if !presence.to_string().contains("rowan") => Ok(()),
            _ => Err(text),
        }
    })
    .await;
}

#[then(expr = "the reconnect is refused with {string}")]
fn the_reconnect_is_refused(world: &mut World, code: String) {
    let reply = parse(&world.player_text_since_offset);
    assert_eq!(reply["payload"]["code"], code.as_str(), "{reply}");
}

/// The reconnect's `claimed` reply holds Rowan under the same token, with `is_missed_truncated`
/// equal to `is_truncated`. Returns its `missed_messages`, each after the old connection's last `seq`.
fn read_missed_messages(world: &World, is_truncated: bool) -> Vec<Value> {
    let reply = parse(&world.player_text_since_offset);
    let payload = &reply["payload"];
    assert_eq!(payload["kind"], "claimed", "{reply}");
    assert_eq!(payload["actor"], "rowan", "{reply}");
    assert_eq!(payload["token"], world.claim_token.as_str(), "{reply}");
    let is_missed_truncated = payload["is_missed_truncated"].as_bool().unwrap_or(false);
    assert_eq!(is_missed_truncated, is_truncated, "{reply}");
    let missed = payload["missed_messages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let seqs: Vec<u64> = missed.iter().map(read_seq).collect();
    assert!(seqs.is_sorted(), "{seqs:?}");
    assert!(seqs.iter().all(|&seq| seq > world.last_seq), "{seqs:?}");
    assert!(seqs.iter().all(|&seq| seq < read_seq(&reply)), "{seqs:?}");
    missed
}

/// The text of each `say` among `missed_messages`, in order.
fn list_texts(missed: &[Value]) -> Vec<String> {
    let says = missed
        .iter()
        .filter(|message| message["payload"]["kind"] == "say");
    let texts = says.map(|message| message["payload"]["text"].as_str().unwrap_or_default());
    texts.map(str::to_string).collect()
}

async fn queue_rowan_wait(world: &mut World) -> Value {
    if host::find_live_mut(world).gm.is_none() {
        host::claim_gm(world).await;
    }
    host::call_gm_tool(world, "queue", r#"{"actor":"rowan","verb":"wait"}"#).await
}

fn parse(line: &str) -> Value {
    serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}\n{line}"))
}

fn read_seq(message: &Value) -> u64 {
    message["seq"]
        .as_u64()
        .unwrap_or_else(|| panic!("no seq\n{message}"))
}

#[when(expr = "play's input ends")]
fn plays_input_ends(world: &mut World) {
    let play = world.play.as_mut().unwrap_or_else(|| panic!("no play"));
    drop(play.stdin.take());
}

#[then(expr = "play exits 0")]
fn play_exits_0(world: &mut World) {
    let play = world.play.as_mut().unwrap_or_else(|| panic!("no play"));
    let status = play
        .child
        .wait()
        .unwrap_or_else(|err| panic!("wait play: {err}"));
    assert!(status.success(), "{status:?}");
}

#[then(expr = "a new player can claim rowan")]
async fn a_new_player_can_hold_rowan(world: &mut World) {
    let reply = parse(&host::claim(world, "rowan").await);
    assert_eq!(reply["payload"]["kind"], "claimed", "{reply}");
}

/// A say past the 64 KiB message cap, so the host drops play's connection.
#[when(expr = "play says a line over the message cap")]
fn play_says_a_line_over_the_cap(world: &mut World) {
    let line = format!("say {}", "n".repeat(70 * 1024));
    let play = world.play.as_mut().unwrap_or_else(|| panic!("no play"));
    let stdin = play.stdin.as_mut().unwrap_or_else(|| panic!("play stdin"));
    writeln!(stdin, "{line}").unwrap_or_else(|err| panic!("write play: {err}"));
    stdin
        .flush()
        .unwrap_or_else(|err| panic!("flush play: {err}"));
}

#[then(expr = "play shows the shop again as rowan")]
async fn play_shows_the_shop_again(world: &mut World) {
    let shown = |stdout: &str| stdout.matches("You are in").count() >= 2;
    super::process::wait_play_until(world, shown, "a second view").await;
}

#[then(expr = "a player can claim and wait")]
async fn a_player_can_hold_rowan_and_wait(world: &mut World) {
    host::release_probe_gm(world).await;
    let pack = host::find_pack(world).to_path_buf();
    host::claim_actor(world, &pack, "harbormouse").await;
    host::send_actor_line(world, "harbormouse", "wait", r#""kind":"round""#).await;
}

#[when(expr = "the GM releases its claim")]
async fn the_gm_releases(world: &mut World) {
    world.last_reply = host::release_gm(world).await;
}

#[then(expr = "the host confirms the GM claim is released")]
fn the_host_confirms_the_gm_release(world: &mut World) {
    assert!(
        world.last_reply.contains("{\"kind\":\"released\"}"),
        "{}",
        world.last_reply
    );
}

#[when(expr = "the GM releases its claim and keeps the session")]
async fn the_gm_releases_and_keeps_the_session(world: &mut World) {
    world.last_reply = host::release_gm_keep_session(world).await;
}

#[when(expr = "another GM connects")]
async fn another_gm_connects(world: &mut World) {
    host::claim_gm(world).await;
}

#[when(expr = "the closed session calls say")]
async fn the_closed_session_calls_say(world: &mut World) {
    world.pack_files_before = support::read_files(host::find_pack(world));
    world.last_reply =
        host::send_closed_gm_tool_call(world, "say", r#"{"to":"session","text":"good evening"}"#)
            .await;
}

#[then(expr = "that call is refused and nothing was written")]
fn that_call_is_refused_and_nothing_was_written(world: &mut World) {
    assert!(
        world.last_reply.contains("\"code\":\"NOT_IN_SPEC\""),
        "{}",
        world.last_reply
    );
    assert_eq!(
        support::read_files(host::find_pack(world)),
        world.pack_files_before,
        "the closed session wrote the pack"
    );
}

#[when(expr = "the GM calls release with a key")]
async fn the_gm_calls_release_with_a_key(world: &mut World) {
    world.last_reply = host::send_gm_tool_call(world, 91, "release", r#"{"now":true}"#).await;
}

#[then(expr = "that call is refused with {string}")]
fn that_call_is_refused_with(world: &mut World, code: String) {
    assert!(
        world.last_reply.contains(&format!("\"code\":\"{code}\"")),
        "{}",
        world.last_reply
    );
    assert!(
        !world.last_reply.contains("{\"kind\":\"released\"}"),
        "{}",
        world.last_reply
    );
}

#[then(expr = "the GM can still say")]
async fn the_gm_can_still_say(world: &mut World) {
    let text =
        host::send_gm_tool_call(world, 93, "say", r#"{"to":"session","text":"still here"}"#).await;
    assert!(text.contains("\"seq\":"), "the GM lost its claim\n{text}");
}

/// Serves a docks copy from a host in this process, on a paused clock, with the GM on `/gm`.
/// `gm_claim_token` keeps the token its hello carried.
#[given(expr = "a docks session with a GM on the game port, served in this process")]
async fn a_docks_session_with_a_gm_on_the_game_port(world: &mut World) {
    let pack = support::copy_pack("docks", "gm-reconnect");
    world.pack = Some(pack.clone());
    host::serve_in_process(world, &pack).await;
    let (gm, hello) = open_gm(world).await;
    world.gm_claim_token = hello["payload"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("no token\n{hello}"))
        .to_string();
    host::find_live_mut(world).ws_gm = Some(gm);
}

/// Opens `/gm` on the game port. Returns the connection and its hello.
async fn open_gm(world: &World) -> (host::Connection, Value) {
    let connection = host::Connection::open(host::find_live(world).game_port, "gm").await;
    let hello = wait::text_after(&connection.text, 0, "\"kind\":\"hello\"").await;
    let hello = parse(hello.lines().next().unwrap_or_default());
    (connection, hello)
}

/// The GM's `/gm` connection closes, and the host lets go of it. `gm_last_seq` keeps the
/// `seq` of the last message it read.
#[when(expr = "the GM's connection drops")]
async fn the_gms_connection_drops(world: &mut World) {
    let gm = host::find_live_mut(world)
        .ws_gm
        .take()
        .unwrap_or_else(|| panic!("no GM on /gm"));
    let text = support::read_text(&gm.text);
    let seqs = text.lines().filter_map(|line| parse(line)["seq"].as_u64());
    world.gm_last_seq = seqs.max().unwrap_or(0);
    gm.close().await;
}

#[when(expr = "rowan queues a wait")]
async fn rowan_queues_a_wait(world: &mut World) {
    let player = host::find_player_client(world, "rowan");
    let id = player.connection.send("wait", json!({}));
    let reply = parse(&player.connection.wait_reply(&id).await);
    assert_eq!(reply["payload"]["kind"], "queued", "{reply}");
}

#[when(expr = "rowan says {string}")]
async fn rowan_says(world: &mut World, text: String) {
    host::send_actor_line(world, "rowan", &format!("say {text}"), "\"kind\":\"say\"").await;
}

/// The lines sent between two advances of the host's clock, within the host's five messages a
/// second.
const SAYS_PER_SECOND: usize = 5;

/// Sends the lines `SAYS_PER_SECOND` at a time, waiting for the last of each batch to come back
/// before the host's clock moves on a second.
#[when(expr = "rowan says {int} lines")]
async fn rowan_says_lines(world: &mut World, count: usize) {
    let mut batch_offset = None;
    for index in 1..=count {
        let offset = host::write_actor_line(world, "rowan", &format!("say line {index}"));
        batch_offset.get_or_insert(offset);
        if index % SAYS_PER_SECOND == 0 || index == count {
            let last_line = format!("\"text\":\"line {index}\"");
            host::wait_actor_from(world, "rowan", batch_offset.take().unwrap_or(0), &last_line)
                .await;
            host::advance(world, Duration::from_secs(1)).await;
        }
    }
}

/// A new `/gm` connection claims with the GM's token, after the last `seq` the old one read.
/// `last_reply` keeps every line after its hello.
#[when(expr = "the GM connects again and claims with its token")]
async fn the_gm_takes_the_claim_back_by_token(world: &mut World) {
    let (gm, _) = open_gm(world).await;
    let args = json!({ "token": world.gm_claim_token, "last_seq": world.gm_last_seq });
    let id = gm.send("claim", args);
    gm.wait_reply(&id).await;
    let text = support::read_text(&gm.text);
    world.last_reply = text.lines().skip(1).collect::<Vec<_>>().join("\n");
    host::find_live_mut(world).ws_gm = Some(gm);
}

/// The GM sends `status` on its `/gm` connection, or calls it over `/mcp` when it has none.
#[when(expr = "the GM reads status")]
async fn the_gm_reads_status(world: &mut World) {
    match &host::find_live(world).ws_gm {
        Some(gm) => {
            let id = gm.send("status", json!({}));
            gm.wait_reply(&id).await;
        }
        None => {
            host::send_gm_tool_call(world, 1, "status", "{}").await;
        }
    }
}

/// The GM's hello: the first line on its `/gm` connection, or its `/mcp` event stream's hello.
#[then(expr = "the GM's hello holds the pack")]
async fn the_gms_hello_holds_the_pack(world: &mut World) {
    let hello = match &host::find_live(world).ws_gm {
        Some(gm) => {
            wait::text_after(&gm.text, 0, r#""kind":"hello""#).await;
            parse(
                support::read_text(&gm.text)
                    .lines()
                    .next()
                    .unwrap_or_default(),
            )
        }
        None => {
            let gm_text = host::drain_gm_text(world);
            gm_text
                .lines()
                .map(parse)
                .map(|event| event["params"].clone())
                .find(|message| message["payload"]["kind"] == "hello")
                .unwrap_or_else(|| panic!("no hello\n{gm_text}"))
        }
    };
    let pack = &hello["payload"]["pack"];
    assert!(
        pack["menu"].as_array().is_some_and(|menu| !menu.is_empty()),
        "{hello}"
    );
}

/// Every status the GM read so far, each a `status` reply on its `/gm` connection or in a
/// `/mcp` tool result.
#[then(expr = "no status the GM read holds the pack")]
async fn no_status_the_gm_read_holds_the_pack(world: &mut World) {
    let messages: Vec<Value> = match &host::find_live(world).ws_gm {
        Some(gm) => support::read_text(&gm.text).lines().map(parse).collect(),
        None => host::read_result_messages(&host::drain_gm_text(world)),
    };
    let statuses: Vec<&Value> = messages
        .iter()
        .filter(|message| message["payload"]["kind"] == "status")
        .collect();
    assert!(!statuses.is_empty(), "no status\n{messages:?}");
    for status in statuses {
        assert!(status["payload"].get("pack").is_none(), "{status}");
    }
}

#[then(expr = "the GM reads the missed say {string}, then a status that still queues rowan's wait")]
fn the_gm_reads_the_missed_say_then_status(world: &mut World, text: String) {
    let messages: Vec<Value> = world.last_reply.lines().map(parse).collect();
    let kinds: Vec<&Value> = messages
        .iter()
        .map(|message| &message["payload"]["kind"])
        .collect();
    assert_eq!(kinds, [&json!("say"), &json!("status")], "{messages:?}");
    assert_eq!(
        messages[0]["payload"]["text"],
        text.as_str(),
        "{messages:?}"
    );
    assert!(read_seq(&messages[0]) > world.gm_last_seq, "{messages:?}");
    let queued = messages[1]["payload"]["queued"].to_string();
    assert!(
        queued.contains("rowan") && queued.contains("wait"),
        "{messages:?}"
    );
}

/// The `status` in `last_reply`, after the `say` messages the GM missed.
fn find_reply_status(world: &World) -> Value {
    let status = world.last_reply.lines().map(parse).next_back();
    status.unwrap_or_else(|| panic!("no reply\n{}", world.last_reply))
}

#[then(expr = "that status leaves out is_missed_truncated")]
fn that_status_leaves_out_is_missed_truncated(world: &mut World) {
    let status = find_reply_status(world);
    assert_eq!(status["payload"]["kind"], "status", "{status}");
    assert!(
        status["payload"].get("is_missed_truncated").is_none(),
        "{status}"
    );
}

#[then(expr = "the GM reads the newest 256 missed says, then a status with is_missed_truncated")]
fn the_gm_reads_the_newest_missed_says_then_a_truncated_status(world: &mut World) {
    let messages: Vec<Value> = world.last_reply.lines().map(parse).collect();
    let (status, says) = messages.split_last().unwrap_or_else(|| panic!("no reply"));
    assert_eq!(status["payload"]["kind"], "status", "{status}");
    assert_eq!(status["payload"]["is_missed_truncated"], true, "{status}");
    let texts: Vec<String> = (45..=300).map(|index| format!("line {index}")).collect();
    assert_eq!(list_texts(says), texts);
}

#[then(expr = "the GM commits rowan's wait and rowan hears the round")]
async fn the_gm_commits_rowans_wait(world: &mut World) {
    let offset = host::find_player_client(world, "rowan")
        .connection
        .text_offset();
    let live = host::find_live(world);
    let gm = live
        .ws_gm
        .as_ref()
        .unwrap_or_else(|| panic!("no GM on /gm"));
    let id = gm.send("commit", json!({ "include_round": true }));
    let reply = parse(&gm.wait_reply(&id).await);
    assert_eq!(reply["payload"]["kind"], "committed", "{reply}");
    host::wait_actor_from(world, "rowan", offset, "\"kind\":\"round\"").await;
}

#[when(regex = r"^(?:another|a new) GM connects on the game port$")]
async fn another_gm_connects_on_the_game_port(world: &mut World) {
    let (gm, _) = open_gm(world).await;
    host::find_live_mut(world).other_gm = Some(Box::new(gm));
}

/// The hello of the GM connection that opened last.
fn read_other_hello(world: &World) -> Value {
    let gm = find_other_gm(world);
    parse(
        support::read_text(&gm.text)
            .lines()
            .next()
            .unwrap_or_default(),
    )
}

fn find_other_gm(world: &World) -> &host::Connection {
    host::find_live(world)
        .other_gm
        .as_deref()
        .unwrap_or_else(|| panic!("no second GM on /gm"))
}

#[then(expr = "that GM's connection is closed")]
async fn that_gms_connection_is_closed(world: &mut World) {
    find_other_gm(world).wait_closed().await;
}

#[then(expr = "that GM's hello carries no token")]
fn that_gms_hello_carries_no_token(world: &mut World) {
    let hello = read_other_hello(world);
    assert_eq!(hello["payload"]["kind"], "hello", "{hello}");
    assert!(hello["payload"].get("token").is_none(), "{hello}");
}

#[then(expr = "that GM's hello carries a new token")]
fn that_gms_hello_carries_a_new_token(world: &mut World) {
    let hello = read_other_hello(world);
    let token = hello["payload"]["token"].as_str().unwrap_or_default();
    assert!(!token.is_empty(), "{hello}");
    assert_ne!(token, world.gm_claim_token, "{hello}");
}

#[then(expr = "that GM's status is refused with {string}")]
async fn that_gms_status_is_refused(world: &mut World, code: String) {
    let gm = find_other_gm(world);
    let id = gm.send("status", json!({}));
    let reply = parse(&gm.wait_reply(&id).await);
    assert_eq!(reply["payload"]["code"], code.as_str(), "{reply}");
}

/// `that GM` is the second GM connection, `the GM` the first. The other token is one no claim
/// ever held.
#[then(
    regex = r#"^(that|the) GM's claim with (another|the old|its) token is refused with "(\w+)"$"#
)]
async fn a_gm_claim_by_token_is_refused(
    world: &mut World,
    gm_word: String,
    token_word: String,
    code: String,
) {
    let live = host::find_live(world);
    let gm = match gm_word.as_str() {
        "that" => find_other_gm(world),
        _ => live
            .ws_gm
            .as_ref()
            .unwrap_or_else(|| panic!("no GM on /gm")),
    };
    let token = match token_word.as_str() {
        "another" => "no-such-token",
        _ => world.gm_claim_token.as_str(),
    };
    let id = gm.send("claim", json!({ "token": token }));
    let reply = parse(&gm.wait_reply(&id).await);
    assert_eq!(reply["payload"]["code"], code.as_str(), "{reply}");
}

#[then(expr = "the host console shows {string}")]
async fn the_host_console_shows(world: &mut World, text: String) {
    host::wait_stdout(world, &text, |stdout| stdout.contains(&text)).await;
}

#[when(expr = "the GM releases its claim on the game port")]
async fn the_gm_releases_its_claim_on_the_game_port(world: &mut World) {
    let live = host::find_live(world);
    let gm = live
        .ws_gm
        .as_ref()
        .unwrap_or_else(|| panic!("no GM on /gm"));
    let id = gm.send("release", json!({}));
    let reply = parse(&gm.wait_reply(&id).await);
    assert_eq!(reply["payload"]["kind"], "released", "{reply}");
}
