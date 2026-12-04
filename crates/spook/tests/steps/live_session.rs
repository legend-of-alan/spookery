//! Steps that start a host on a docks copy and play it as the player and GM, run `spook` as
//! the operator, and check the player's replies, the save and world time.

use std::fs;

use cucumber::{given, then, when};
use spookery_engine::testing::replay_world;

use crate::support;
use crate::World;

use super::host;

#[when(expr = "the operator runs spook round")]
async fn the_operator_runs_spook_round(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["round", pack.to_str().unwrap()]).await;
}

#[when(expr = "the operator runs status")]
async fn the_operator_runs_status(world: &mut World) {
    let pack = support::build_pack_arg(host::find_pack(world));
    host::run(world, &["status", &pack]).await;
}

#[when(expr = "the operator passes {string} as --addr {word} {word}")]
async fn the_operator_passes_an_address_before_or_after_a_command(
    world: &mut World,
    addr: String,
    placement: String,
    command: String,
) {
    let pack = host::find_pack(world).to_path_buf();
    let addr_args = ["--addr", addr.as_str()];
    let command_args = [command.as_str()];
    let (leading_args, trailing_args): (&[&str], &[&str]) = match placement.as_str() {
        "after" => (&command_args, &addr_args),
        "before" => (&addr_args, &command_args),
        other => panic!("unknown placement {other}"),
    };
    host::run(world, &[leading_args, trailing_args].concat()).await;
    if world.exit_code == Some(2) {
        let pack_args = [pack.to_str().unwrap()];
        host::run(world, &[leading_args, trailing_args, &pack_args].concat()).await;
    }
}

#[when(expr = "the player waits")]
async fn the_player_waits(world: &mut World) {
    let (offset, text_since_offset) = host::send_player_line(world, "wait", "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[when(expr = "the player travels to {string}")]
async fn the_player_travels_to(world: &mut World, place: String) {
    let (offset, text_since_offset) =
        host::send_player_line(world, &format!("travel {place}"), "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[when(expr = "rowan goes via stairs at tick {int}")]
async fn rowan_goes_via_stairs_at_tick(world: &mut World, world_time_ticks: u64) {
    assert_eq!(
        replay_world(host::find_pack(world)).world_time,
        world_time_ticks
    );
    let (offset, text_since_offset) =
        host::send_player_line(world, "travel stairs", "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[when(expr = "the GM commits the round")]
async fn the_gm_commits_the_round(world: &mut World) {
    world.last_reply =
        host::send_gm_tool_call(world, 2, "commit", r#"{"include_round":true}"#).await;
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

#[then(expr = "save.yaml is unchanged since the seat")]
fn save_is_unchanged_since_the_seat(world: &mut World) {
    let claimed_save = &host::find_live(world).seated_save;
    let now = fs::read(host::find_pack(world).join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    assert_eq!(&now, claimed_save);
}

#[then(expr = "world_time reaches 1085")]
async fn world_time_reaches_1085(world: &mut World) {
    host::wait_round(world, 1085).await;
}

#[given(expr = "a docks table with a seated GM")]
async fn a_docks_table_with_a_seated_gm(world: &mut World) {
    let pack = support::copy_pack("docks", "gm-seat");
    let save_bytes = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    host::listen(world, &pack).await;
    host::seat_gm(world).await;
    host::find_live_mut(world).opened_save = save_bytes;
    world.pack = Some(pack);
}

#[given(expr = "a docks table with a seated player")]
async fn a_docks_table_with_a_seated_player(world: &mut World) {
    let pack = support::copy_pack("docks", "speech");
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "a docks table with a GM and a seated player")]
async fn a_docks_table_with_a_gm_and_a_seated_player(world: &mut World) {
    let pack = support::copy_pack("docks", "round");
    host::listen(world, &pack).await;
    host::seat_gm(world).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}
