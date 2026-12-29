use std::fs;

use cucumber::{given, then, when};
use serde_json::Value;

use crate::World;

use super::host;

/// Serve the pack from a host in this process and claim Rowan.
#[given(expr = "the host serves the pack in this process with a claimed PC")]
async fn the_host_serves_the_pack_in_this_process_with_a_claimed_pc(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
}

/// The next fsync of journal bundle `bundle_index` fails once, and later ones write.
#[when(expr = "the next fsync of journal bundle {int} fails")]
fn the_next_fsync_of_journal_bundle_fails(world: &mut World, bundle_index: u32) {
    let pack = host::find_pack(world);
    let bundle_path = spookery_engine::testing::journal::build_open_bundle_path(pack, bundle_index);
    spookery_engine::testing::injected_fault::fail_next(&bundle_path);
}

/// A directory where the tape file goes, so opening it fails on every platform.
#[when(expr = "the tape cannot be written")]
fn the_tape_cannot_be_written(world: &mut World) {
    let tape_path = host::find_pack(world).join("state/tape.jsonl");
    let _ = fs::remove_file(&tape_path);
    fs::create_dir(&tape_path).unwrap_or_else(|err| panic!("tape dir: {err}"));
}

/// A directory where the open bundle was, so reading it fails on every platform.
#[when(expr = "the open journal bundle cannot be read")]
fn the_open_journal_bundle_cannot_be_read(world: &mut World) {
    let bundle_path = spookery_engine::testing::journal::find_open_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no open bundle"));
    fs::remove_file(&bundle_path).unwrap_or_else(|err| panic!("remove bundle: {err}"));
    fs::create_dir(&bundle_path).unwrap_or_else(|err| panic!("bundle dir: {err}"));
}

/// Moves the open bundle aside and puts a directory at its path, so appending to it fails.
#[when(expr = "the open journal bundle cannot be written")]
fn the_open_journal_bundle_cannot_be_written(world: &mut World) {
    let bundle_path = spookery_engine::testing::journal::find_open_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no open bundle"));
    fs::rename(&bundle_path, bundle_path.with_extension("aside"))
        .unwrap_or_else(|err| panic!("move bundle aside: {err}"));
    fs::create_dir(&bundle_path).unwrap_or_else(|err| panic!("bundle dir: {err}"));
}

#[when(expr = "the open journal bundle can be written again")]
fn the_open_journal_bundle_can_be_written_again(world: &mut World) {
    let bundle_path =
        spookery_engine::testing::journal::build_open_bundle_path(host::find_pack(world), 0);
    let aside_path = bundle_path.with_extension("aside");
    fs::remove_dir(&bundle_path).unwrap_or_else(|err| panic!("remove bundle dir: {err}"));
    fs::rename(&aside_path, &bundle_path).unwrap_or_else(|err| panic!("restore bundle: {err}"));
}

#[when(expr = "the player tries to say {string}")]
async fn the_player_tries_to_say(world: &mut World, text: String) {
    let (offset, text_since_offset) =
        host::send_player_line(world, &format!("say {text}"), "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

/// Rewrites the last line of the open bundle and keeps its stored checksum, so the bundle
/// no longer ends at the line the session last wrote.
#[when(expr = "the last journal line is changed under the live session")]
fn the_last_journal_line_is_changed(world: &mut World) {
    let bundle_path = spookery_engine::testing::journal::find_open_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no open bundle"));
    spookery_engine::testing::journal::edit_open_text(&bundle_path, |text| {
        let last = text
            .lines()
            .last()
            .unwrap_or_else(|| panic!("empty bundle"));
        let mut line: Value = serde_json::from_str(last).unwrap_or_else(|err| panic!("{err}"));
        line["rows"]["world_time"] = Value::from(1);
        let changed = text.replacen(last, &line.to_string(), 1);
        assert_ne!(changed, text);
        changed
    });
}

/// Reads the clock from the host status, which shows the host's world in memory, not the journal.
#[then(expr = "the host status still shows world_time {int} and state_rev {int}")]
async fn the_host_status_still_shows(world: &mut World, world_time: u64, state_rev: u64) {
    let payload = host::read_status(world).await;
    let clock = (
        payload["world_time"].as_u64(),
        payload["state_rev"].as_u64(),
    );
    assert_eq!(clock, (Some(world_time), Some(state_rev)), "{payload}");
}

#[when(expr = "a heartbeat passes")]
async fn a_heartbeat_passes(world: &mut World) {
    host::run_heartbeat(world).await;
}

/// A `refused` that answers no command of the GM's.
#[then(expr = "the GM is refused with {string}")]
async fn the_gm_is_refused_with(world: &mut World, code: String) {
    host::wait_gm_text(world, &format!("\"kind\":\"refused\",\"code\":\"{code}\"")).await;
}

#[then(expr = "the host console shows {string} once")]
async fn the_host_console_shows_once(world: &mut World, line: String) {
    let stdout = host::wait_stdout(world, &line, |stdout| stdout.contains(&line)).await;
    assert_eq!(stdout.matches(&line).count(), 1, "{stdout}");
}
