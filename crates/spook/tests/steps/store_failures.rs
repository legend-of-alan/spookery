use std::fs;

use cucumber::{then, when};
use serde_json::Value;

use crate::World;

use super::host;

/// A directory where the tape file goes, so opening it fails on every platform.
#[when(expr = "the tape cannot be written")]
fn the_tape_cannot_be_written(world: &mut World) {
    let tape = host::find_pack(world).join("state/tape.jsonl");
    let _ = fs::remove_file(&tape);
    fs::create_dir(&tape).unwrap_or_else(|err| panic!("tape dir: {err}"));
}

/// A directory where the open bundle was, so reading it fails on every platform.
#[when(expr = "the live journal bundle cannot be read")]
fn the_live_journal_bundle_cannot_be_read(world: &mut World) {
    let path = spookery_engine::testing::journal::find_open_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no open bundle"));
    fs::remove_file(&path).unwrap_or_else(|err| panic!("remove bundle: {err}"));
    fs::create_dir(&path).unwrap_or_else(|err| panic!("bundle dir: {err}"));
}

#[when(expr = "the player tries to say {string}")]
async fn the_player_tries_to_say(world: &mut World, text: String) {
    let (offset, text_since_offset) =
        host::send_player_line(world, &format!("say {text}"), "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

/// Rewrites the last record of the open bundle and keeps its stored state checksum, so the chain
/// the session last wrote no longer ends the journal.
#[when(expr = "the last journal record is changed under the live session")]
fn the_last_journal_record_is_changed(world: &mut World) {
    let path = spookery_engine::testing::journal::find_open_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no open bundle"));
    spookery_engine::testing::journal::edit_open_text(&path, |text| {
        let last = text
            .lines()
            .last()
            .unwrap_or_else(|| panic!("empty bundle"));
        let mut record: Value = serde_json::from_str(last).unwrap_or_else(|err| panic!("{err}"));
        record["rows"]["world_time"] = Value::from(1);
        let changed = text.replacen(last, &record.to_string(), 1);
        assert_ne!(changed, text);
        changed
    });
}

/// Reads the clock from the host status, which shows the host's world in memory, not the journal.
#[then(expr = "the host status still shows world_time {int} and state_rev {int}")]
async fn the_host_status_still_shows(world: &mut World, world_time: u64, state_rev: u64) {
    let body = host::call_status(world).await;
    let clock = (body["world_time"].as_u64(), body["state_rev"].as_u64());
    assert_eq!(clock, (Some(world_time), Some(state_rev)), "{body}");
}
