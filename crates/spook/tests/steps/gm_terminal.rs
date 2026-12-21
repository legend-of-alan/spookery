use spookery_engine::testing::replay_world;
use std::io::Write;

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use serde_json::Value;

use crate::support::{self, Process};
use crate::World;

use super::host::{self, wait};
use super::scripted_gm::DroppingProxy;

/// The start of the hello as raw mode prints it.
const HELLO_JSON: &str = r#"{"payload":{"kind":"hello""#;

#[when(expr = "play and a human GM share a free loopback port")]
async fn play_and_a_human_gm_share_a_port(world: &mut World) {
    let addr = connect_gm(world, false).await;
    play_as_pc_at(world, &addr, None).await;
}

#[when(expr = "play and a human GM share a free loopback port, both with raw messages")]
async fn play_and_a_human_gm_share_a_port_raw(world: &mut World) {
    let addr = connect_gm(world, true).await;
    world.play = Some(super::process::spawn_play(&addr, "rowan", &["--raw"]));
    super::process::wait_play(world, "\"kind\":\"actor_view\"").await;
}

#[when(expr = "two players and a human GM share a free loopback port")]
async fn two_players_and_a_human_gm_share_a_port(world: &mut World) {
    let addr = connect_gm(world, false).await;
    play_as_pc_at(world, &addr, Some("rowan")).await;
    play_as_pc_at(world, &addr, Some("wren")).await;
}

#[when(expr = "a human GM connects on a free loopback port")]
async fn a_human_gm_connects(world: &mut World) {
    let _ = connect_gm(world, false).await;
}

#[when(expr = "a human GM connects with raw messages on a free loopback port")]
async fn a_human_gm_connects_raw(world: &mut World) {
    let _ = connect_gm(world, true).await;
}

#[when(expr = "the player says hello to the GM")]
fn the_player_says_hello(world: &mut World) {
    write_play(
        world.play.as_mut().unwrap_or_else(|| panic!("no play")),
        "say hello",
    );
}

#[when(expr = "the GM says {string}")]
fn the_gm_says(world: &mut World, text: String) {
    write_gm(world, &format!("say {text}"));
}

#[when(expr = "the GM queues Mira's door note and commits")]
fn the_gm_queues_the_door_note_and_commits(world: &mut World) {
    write_gm(world, "queue mira leave_door_note");
    write_gm(world, "commit");
}

#[given(expr = "a docks session with a GM and {string} claimed")]
async fn a_docks_session_with_a_gm_and_a_claim(world: &mut World, actor_id: String) {
    let pack = support::copy_pack("docks", "typed-gm");
    world.pack = Some(pack.clone());
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, &actor_id).await;
    let addr = host::read_game_addr(world);
    world.gm = Some(support::spawn(&["gm", "--addr", &addr]));
    wait_gm(world, "Commands:").await;
}

#[when(expr = "the GM queues {string} for {string} and commits")]
fn the_gm_queues_for_and_commits(world: &mut World, verb_id: String, actor: String) {
    write_gm(world, &format!("queue {actor} {verb_id}"));
    write_gm(world, "commit");
}

#[then(expr = "the GM terminal shows one roll line and one dice line for {string}")]
async fn the_gm_shows_one_roll_and_one_dice(world: &mut World, shown: String) {
    let queued = format!("{shown} queued:");
    wait_gm(world, "dice ").await;
    let stdout = capture_gm_stdout(world);
    let rolls = stdout
        .lines()
        .filter(|line| line.starts_with("Roll:"))
        .count();
    let dice = stdout
        .lines()
        .filter(|line| line.starts_with("dice "))
        .count();
    assert_eq!(rolls, 1, "{stdout}");
    assert_eq!(dice, 1, "{stdout}");
    assert!(stdout.contains(&queued), "{stdout}");
}

/// Play holds Rowan, so the GM drives Wren.
#[when(expr = "the GM queues Wren's exert and commits")]
async fn the_gm_queues_exert_and_commits(world: &mut World) {
    let before = count_gm_matches(world, "Queue:");
    write_gm(world, "queue wren exert");
    write_gm(world, "commit");
    write_gm(world, "status");
    wait_gm_count(world, "Queue:", before + 1).await;
}

/// A `status` the GM types is answered with one more queue line.
#[then(expr = "the GM answers a status it types")]
async fn the_gm_answers_a_status_it_types(world: &mut World) {
    let before = count_gm_matches(world, "Queue:");
    write_gm(world, "status");
    wait_gm_count(world, "Queue:", before + 1).await;
}

/// The GM terminal connects through a proxy a step can drop and hold, to a host served in this
/// process, with rowan claimed.
#[given(
    expr = "a docks session served in this process with spook gm behind a proxy that can drop, and rowan claimed"
)]
async fn a_docks_session_with_spook_gm_behind_a_proxy(world: &mut World) {
    let pack = support::copy_pack("docks", "gm-terminal-proxy");
    world.pack = Some(pack.clone());
    host::serve_in_process(world, &pack).await;
    host::claim_actor(world, &pack, "rowan").await;
    let game_addr = format!("127.0.0.1:{}", host::find_live(world).game_port);
    let proxy = DroppingProxy::open(game_addr.parse().unwrap()).await;
    world.gm = Some(support::spawn(&["gm", "--addr", &proxy.addr.to_string()]));
    world.gm_proxy = Some(proxy);
    wait_gm(world, "Commands:").await;
}

/// The GM client's connection closes, and the proxy keeps the connection it opens next
/// waiting.
#[when(expr = "the GM client's connection drops while the proxy holds new connections")]
async fn the_gm_clients_connection_drops_and_new_ones_wait(world: &mut World) {
    let proxy = find_gm_proxy(world);
    proxy.hold_new_connections();
    proxy.drop_connections().await;
}

#[when(expr = "the proxy lets the GM client connect again")]
fn the_proxy_lets_the_gm_client_connect_again(world: &mut World) {
    find_gm_proxy(world).release_new_connections();
}

fn find_gm_proxy(world: &World) -> &DroppingProxy {
    world
        .gm_proxy
        .as_ref()
        .unwrap_or_else(|| panic!("no proxy in front of the GM"))
}

#[when(expr = "each player queues a wait")]
fn each_player_queues_a_wait(world: &mut World) {
    write_play(
        world.play.as_mut().unwrap_or_else(|| panic!("no play")),
        "wait",
    );
    let extra = world
        .plays
        .first_mut()
        .unwrap_or_else(|| panic!("no second play"));
    write_play(extra, "wait");
}

#[when(expr = "the GM commits the queue")]
fn the_gm_commits(world: &mut World) {
    write_gm(world, "commit");
}

#[when(expr = "another GM tries to claim the GM role")]
async fn another_gm_tries_to_claim(world: &mut World) {
    let addr = host::read_game_addr(world);
    host::run(world, &["gm", "--addr", &addr]).await;
}

/// A say past the 64 KiB message cap, so the host drops the GM terminal's connection.
#[when(expr = "the GM says a line over the message cap")]
fn the_gm_says_a_line_over_the_cap(world: &mut World) {
    write_gm(world, &format!("say {}", "n".repeat(70 * 1024)));
}

#[when(expr = "the GM types {string}")]
fn the_gm_types(world: &mut World, line: String) {
    write_gm(world, &line);
}

#[when(expr = "the GM queues an unknown verb")]
fn the_gm_queues_an_unknown_verb(world: &mut World) {
    write_gm(world, "queue mira not_a_verb");
}

#[when(expr = "spook run stops")]
fn spook_run_stops(world: &mut World) {
    host::find_live_mut(world).process.take();
}

#[then(expr = "the GM exits")]
async fn the_gm_exits(world: &mut World) {
    let gm = world.gm.as_mut().unwrap_or_else(|| panic!("no gm"));
    let status = wait::until("the gm to exit", async || {
        let status = gm.child.try_wait().unwrap_or_else(|err| panic!("{err}"));
        status.ok_or("still running")
    })
    .await;
    let stderr = support::read_text(&gm.stderr);
    assert!(status.success(), "gm exited {status:?}\n{stderr}");
}

#[then(expr = "the GM shows {string}")]
async fn the_gm_shows(world: &mut World, text: String) {
    wait_gm(world, &text).await;
}

#[then(expr = "the GM shows {string} before {string}")]
fn the_gm_shows_before(world: &mut World, first: String, second: String) {
    let stdout = capture_gm_stdout(world);
    let first_at = stdout.find(&first).unwrap_or_else(|| panic!("{stdout}"));
    let second_at = stdout.find(&second).unwrap_or_else(|| panic!("{stdout}"));
    assert!(first_at < second_at, "{stdout}");
}

#[then(expr = "the GM shows each of these blocks:")]
async fn the_gm_shows_each_block(world: &mut World, step: &Step) {
    for block in super::cli::split_blocks(step) {
        wait_gm(world, block).await;
    }
}

#[then(expr = "the GM does not show {string}")]
fn the_gm_does_not_show(world: &mut World, text: String) {
    let stdout = capture_gm_stdout(world);
    assert!(!stdout.contains(&text), "{stdout}");
}

#[then(expr = "the GM shows {int} rolls")]
fn the_gm_shows_rolls(world: &mut World, rolls: usize) {
    let stdout = capture_gm_stdout(world);
    let shown = stdout.matches("Roll: ").count();
    assert_eq!(shown, rolls, "{stdout}");
}

#[then(expr = "the GM shows protocol JSON")]
fn the_gm_shows_protocol_json(world: &mut World) {
    let stdout = capture_gm_stdout(world);
    assert!(stdout.contains(HELLO_JSON), "{stdout}");
}

#[then(expr = "the GM's status holds no gm_notes")]
async fn the_gms_status_holds_no_gm_notes(world: &mut World) {
    let gm = world.gm.as_mut().unwrap_or_else(|| panic!("no gm"));
    let has_status = |stdout: &str| find_status(stdout).is_some();
    let stdout = super::process::wait_until(gm, has_status, "a whole status line").await;
    let status = find_status(&stdout).unwrap_or_else(|| panic!("{stdout}"));
    assert!(
        status["payload"]["pack"].get("gm_notes").is_none(),
        "{status}"
    );
}

#[then(expr = "the GM's perceive of the shop holds the gm_notes {string}")]
async fn the_gms_shop_perceive_holds_the_gm_notes(world: &mut World, notes: String) {
    let view = wait_place_view(world, "docks_shop").await;
    assert_eq!(view["payload"]["gm_notes"], notes, "{view}");
}

#[then(expr = "the GM's perceive of the street holds gm_notes cut at {int} characters")]
async fn the_gms_street_perceive_holds_cut_gm_notes(world: &mut World, chars: usize) {
    let view = wait_place_view(world, "docks_street").await;
    assert_eq!(view["payload"]["gm_notes"], "n".repeat(chars), "{view}");
}

#[then(expr = "the GM's perceive of Mira's Rooms holds no gm_notes")]
async fn the_gms_rooms_perceive_holds_no_gm_notes(world: &mut World) {
    let view = wait_place_view(world, "mira_rooms").await;
    assert!(view["payload"].get("gm_notes").is_none(), "{view}");
}

/// The `place_view` of `place_id` in the raw GM output, once its whole line has arrived.
async fn wait_place_view(world: &mut World, place_id: &str) -> Value {
    let gm = world.gm.as_mut().unwrap_or_else(|| panic!("no gm"));
    let has_view = |stdout: &str| find_place_view(stdout, place_id).is_some();
    let stdout = super::process::wait_until(gm, has_view, "a whole place_view line").await;
    find_place_view(&stdout, place_id).unwrap_or_else(|| panic!("{stdout}"))
}

fn find_place_view(stdout: &str, place_id: &str) -> Option<Value> {
    (stdout.lines())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|message| {
            message["payload"]["kind"] == "place_view" && message["payload"]["place"] == place_id
        })
}

#[then(expr = "the GM shows no protocol JSON")]
fn the_gm_shows_no_protocol_json(world: &mut World) {
    let stdout = capture_gm_stdout(world);
    assert!(!stdout.contains("\"kind\":"), "{stdout}");
}

#[then(expr = "world time advanced one live tick")]
async fn world_time_advanced(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    wait::until("world_time 1085", async || {
        match replay_world(&pack).world_time {
            1085 => Ok(()),
            now => Err(now),
        }
    })
    .await;
}

#[then(expr = "the GM's stderr shows {string}")]
async fn the_gm_stderr_shows(world: &mut World, text: String) {
    let gm = world.gm.as_mut().unwrap_or_else(|| panic!("no gm"));
    wait::until(&text, async || {
        let stderr = support::read_text(&gm.stderr);
        if stderr.contains(&text) {
            return Ok(());
        }
        if let Some(status) = gm.child.try_wait().unwrap_or_else(|err| panic!("{err}")) {
            panic!("gm exited {status:?}\nstderr:\n{stderr}");
        }
        Err(stderr)
    })
    .await;
}

/// The first `status` message in raw `stdout`, once its whole line has arrived.
fn find_status(stdout: &str) -> Option<Value> {
    (stdout.lines())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|message| message["payload"]["kind"] == "status")
}

async fn connect_gm(world: &mut World, raw: bool) -> String {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    let addr = host::read_game_addr(world);
    let mut args = vec!["gm".to_string(), "--addr".to_string(), addr.clone()];
    if raw {
        args.push("--raw".to_string());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    world.gm = Some(support::spawn(&refs));
    let needle = if raw { HELLO_JSON } else { "Commands:" };
    wait_gm(world, needle).await;
    addr
}

async fn play_as_pc_at(world: &mut World, addr: &str, as_player: Option<&str>) {
    let mut play = super::process::spawn_play(addr, as_player.unwrap_or("rowan"), &[]);
    super::process::wait_until(
        &mut play,
        |stdout| stdout.contains("You are in"),
        "You are in",
    )
    .await;
    if world.play.is_none() {
        world.play = Some(play);
    } else {
        world.plays.push(play);
    }
}

fn write_play(play: &mut Process, line: &str) {
    let stdin = play.stdin.as_mut().unwrap_or_else(|| panic!("play stdin"));
    writeln!(stdin, "{line}").unwrap_or_else(|err| panic!("write play: {err}"));
    stdin
        .flush()
        .unwrap_or_else(|err| panic!("flush play: {err}"));
}

fn write_gm(world: &mut World, line: &str) {
    let gm = world.gm.as_mut().unwrap_or_else(|| panic!("no gm"));
    let stdin = gm.stdin.as_mut().unwrap_or_else(|| panic!("gm stdin"));
    writeln!(stdin, "{line}").unwrap_or_else(|err| panic!("write gm: {err}"));
    stdin
        .flush()
        .unwrap_or_else(|err| panic!("flush gm: {err}"));
}

async fn wait_gm(world: &mut World, needle: &str) {
    let gm = world.gm.as_mut().unwrap_or_else(|| panic!("no gm"));
    super::process::wait_until(gm, |stdout| stdout.contains(needle), needle).await;
}

fn count_gm_matches(world: &mut World, needle: &str) -> usize {
    capture_gm_stdout(world).matches(needle).count()
}

async fn wait_gm_count(world: &mut World, needle: &str, count: usize) {
    let gm = world.gm.as_mut().unwrap_or_else(|| panic!("no gm"));
    let enough = |stdout: &str| stdout.matches(needle).count() >= count;
    world.stdout = super::process::wait_until(gm, enough, &format!("{count} x {needle}")).await;
}

fn capture_gm_stdout(world: &mut World) -> String {
    let gm = world.gm.as_ref().unwrap_or_else(|| panic!("no gm"));
    let text = support::read_text(&gm.stdout);
    world.stdout = text.clone();
    text
}
