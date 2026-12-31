//! Steps that start a host on a docks copy and play it as the player and GM, and check the
//! player's replies, the save and world time.

use std::fs;
use std::time::Duration;

use cucumber::{given, then, when};

use crate::support;
use crate::World;

use super::host;

#[when(expr = "the player waits")]
async fn the_player_waits(world: &mut World) {
    let (offset, text_since_offset) = host::run_player_line(world, "wait").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[when(expr = "the player travels to {string}")]
async fn the_player_travels_to(world: &mut World, area: String) {
    let (offset, text_since_offset) = host::run_player_line(world, &format!("travel {area}")).await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

/// A verb the host queues or refuses, with no heartbeat after it.
#[when(expr = "the player queues {string}")]
async fn the_player_queues(world: &mut World, line: String) {
    let (offset, text_since_offset) = host::send_player_line(world, &line, "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

/// `last_reply` keeps the GM's `round` message, when a GM is connected.
#[when(expr = "the next heartbeat runs a round")]
async fn the_next_heartbeat_runs_a_round(world: &mut World) {
    if host::find_live(world).gm.is_some() {
        world.last_reply = host::run_gm_round(world).await;
    } else {
        host::run_heartbeat(world).await;
    }
}

#[then(expr = "the player line is queued")]
fn the_player_line_is_queued(world: &mut World) {
    assert!(
        world
            .player_text_since_offset
            .contains("\"kind\":\"queued\""),
        "{}",
        world.player_text_since_offset
    );
    assert!(
        !world
            .player_text_since_offset
            .contains("\"kind\":\"attempt_outcome\""),
        "{}",
        world.player_text_since_offset
    );
    world.player_text_offset = host::read_player_text_offset(world);
}

/// The player's line was refused with `refusal`: its code, or `CODE: detail` for a refusal
/// that carries a detail.
#[then(expr = "the player is refused with {string}")]
fn the_player_is_refused_with(world: &mut World, refusal: String) {
    let wire = match refusal.split_once(": ") {
        Some((code, detail)) => format!("\"code\":\"{code}\",\"detail\":\"{detail}\""),
        None => format!("\"code\":\"{refusal}\""),
    };
    assert!(
        world.player_text_since_offset.contains(&wire),
        "{}",
        world.player_text_since_offset
    );
}

#[then(expr = "world_time reaches {int}")]
async fn world_time_reaches(world: &mut World, world_time: u64) {
    host::wait_round(world, world_time).await;
}

#[given(expr = "a docks session with a GM")]
async fn a_docks_session_with_a_gm(world: &mut World) {
    let pack = support::copy_pack("docks", "gm-claim");
    let save_bytes = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    host::serve_in_process(world, &pack).await;
    host::claim_gm(world).await;
    host::find_live_mut(world).opened_save = save_bytes;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with a claimed PC")]
async fn a_docks_session_with_a_claimed_pc(world: &mut World) {
    let pack = support::copy_pack("docks", "speech");
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with a GM and a claimed PC")]
async fn a_docks_session_with_a_gm_and_a_claimed_pc(world: &mut World) {
    let pack = support::copy_pack("docks", "round");
    host::serve_in_process(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

/// Serves a docks copy whose NPCs have no habits, so only a queued verb makes a round, and that
/// takes a checkpoint every 10 rounds.
#[given(expr = "a docks session with a GM and a claimed PC where no habit acts")]
async fn a_docks_session_where_no_habit_acts(world: &mut World) {
    let pack = support::copy_pack("docks", "quiet");
    spookery_engine::testing::turn_off_habits(&pack);
    support::set_pack_rounds(&pack, "checkpoint_every", 10);
    support::match_save_to_pack(&pack);
    host::serve_in_process(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with a claimed PC where heartbeat_ms is {int}")]
async fn a_docks_session_where_heartbeat_ms_is(world: &mut World, heartbeat_ms: u64) {
    let pack = support::copy_pack("docks", "heartbeat-ms");
    support::add_time_key(&pack, "heartbeat_ms", &heartbeat_ms.to_string());
    support::match_save_to_pack(&pack);
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

/// Keeps the length of what the first player and the GM have read before the first heartbeat, once
/// each has read the reply to its own `look` or `status`.
#[when(expr = "{int} heartbeats pass with no verb queued")]
async fn heartbeats_pass(world: &mut World, count: usize) {
    host::send_player_line(world, "look", "\"kind\":\"actor_view\"").await;
    world.player_text_offset = host::read_player_text_offset(world);
    if host::find_live(world).gm.is_some() {
        host::send_gm_command(world, "status", "{}").await;
        world.gm_text_offset = host::read_gm_text(world).len();
    }
    for _ in 0..count {
        host::run_heartbeat(world).await;
    }
}

/// Each reads its own `status` or `look` reply next, so nothing came before it.
#[then(expr = "neither the player nor the GM got a message")]
async fn neither_got_a_message(world: &mut World) {
    let gm_text = host::send_gm_command(world, "status", "{}").await;
    assert_eq!(host::parse_messages(&gm_text).len(), 1, "{gm_text}");
    let gm_text = host::read_gm_text(world)[world.gm_text_offset..].to_string();
    assert_eq!(host::parse_messages(&gm_text).len(), 1, "{gm_text}");
    the_player_got_no_message(world).await;
}

/// The player reads its own `look` reply next, so nothing came before it.
#[then(expr = "the player got no message")]
async fn the_player_got_no_message(world: &mut World) {
    let offset = world.player_text_offset;
    host::send_player_line(world, "look", "\"kind\":\"actor_view\"").await;
    let player_text = host::read_player_text(world)[offset..].to_string();
    assert_eq!(host::parse_messages(&player_text).len(), 1, "{player_text}");
}

/// Reads the clock the host holds in memory.
#[then(expr = "the world clock is at tick {int}")]
async fn the_world_clock_is_at(world: &mut World, world_time: u64) {
    let status = host::read_status(world).await;
    assert_eq!(status["world_time"], world_time, "{status}");
}

#[when(expr = "{int} millisecond(s) pass(es) on the host's clock")]
async fn milliseconds_pass(world: &mut World, milliseconds: u64) {
    host::settle(world).await;
    host::advance(world, Duration::from_millis(milliseconds)).await;
    host::settle(world).await;
}

#[then(expr = "the player gets the round at tick {int}, then a view of {word}")]
async fn the_player_gets_the_round_then_a_view(world: &mut World, world_time: u64, area: String) {
    let view_start = format!("\"area\":{{\"area\":\"{area}\"");
    let text = host::wait_player_from(world, world.player_text_offset, &view_start).await;
    let round_start = format!("\"world_time\":{world_time}");
    let round_at = text.find(&round_start).unwrap_or_else(|| panic!("{text}"));
    assert!(round_at < text.find(&view_start).unwrap(), "{text}");
}

#[when(expr = "the host serves the pack")]
async fn the_host_serves_the_pack(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::serve_in_process(world, &pack).await;
}
