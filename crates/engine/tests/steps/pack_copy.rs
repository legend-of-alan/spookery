//! A copied docks pack on disk: writing and reading its files, and what a host that stops or
//! leaves temp files behind commits to it.

use cucumber::{given, then, when};

use std::fs;
use std::path::{Path, PathBuf};

use spookery_engine::testing::{self as support, resume};
use spookery_engine::{ecs, Save};

use super::habits::count_lamp_oil;
use crate::{build_rowan_presence, World};

/// Write `text` to `path`, making its folders first.
pub(crate) fn write_text(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|err| panic!("mkdir {}: {err}", parent.display()));
    }
    fs::write(path, text).unwrap_or_else(|err| panic!("write {}: {err}", path.display()));
}

/// Every file under `root`, by its path from `root`, with its bytes, in path order.
pub(crate) fn read_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_path_buf();
                out.push((rel, fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

/// A world with no actors, for world `world_id` at pack revision `rev`.
pub(crate) fn build_empty_world(world_id: &str, rev: &str) -> ecs::World<Save> {
    let rules_rev = spookery_engine::testing::RULES_REV;
    let text = format!(
        "\
schema: save
world: {world_id}
pack_rev: \"{rev}\"
rules_rev: {rules_rev}
state_rev: 0
round_index: 0
world_time: 0
last_round_at: \"2026-01-01T00:00:00Z\"
"
    );
    let save = spookery_engine::parse_save(&text).unwrap_or_else(|err| panic!("save: {err:?}"));
    ecs::World::new(save)
}

#[given(expr = "a docks table")]
fn a_docks_table(world: &mut World) {
    let pack = support::copy_pack("docks", "crash");
    world.save_before = fs::read_to_string(pack.join("state/save.yaml")).unwrap();
    world.pack = Some(pack);
}

#[when(expr = "a player queues take lamp_oil and the host stops before a round")]
fn a_player_queues_take_and_the_host_stops(world: &mut World) {
    let mut host = resume(world.pack());
    host.queue_player_verb(
        &build_rowan_presence(),
        &"rowan".into(),
        "take",
        Some("lamp_oil"),
    )
    .unwrap();
    assert_eq!(host.queued_intents().len(), 1);
}

#[when(expr = "a save.yaml.tmp and a bundle-0000.jsonl.gz.tmp are left under state\\/")]
fn stray_temp_files_are_left(world: &mut World) {
    let state = world.pack().join("state");
    write_text(&state.join("save.yaml.tmp"), "half");
    write_text(&state.join("journal/bundle-0000.jsonl.gz.tmp"), "half");
}

#[when(expr = "the table is opened again")]
fn the_table_is_opened_again(world: &mut World) {
    drop(resume(world.pack()));
}

#[then(expr = "the save bytes are unchanged")]
fn the_save_bytes_are_unchanged(world: &mut World) {
    let save = fs::read(world.pack().join("state/save.yaml")).unwrap();
    assert_eq!(save, world.save_before.as_bytes());
}

#[then(expr = "the next host opens at the same state_rev with the same lamp oil")]
fn the_next_host_opens_at_the_same_state(world: &mut World) {
    let before = ecs::World::new(spookery_engine::parse_save(&world.save_before).unwrap());
    let session = resume(world.pack());
    assert_eq!(session.world().state_rev, before.state_rev);
    assert_eq!(count_lamp_oil(session.world()), count_lamp_oil(&before));
}

#[then(expr = "no .tmp file remains under state\\/")]
fn no_tmp_file_remains_under_state(world: &mut World) {
    let left: Vec<PathBuf> = read_files(&world.pack().join("state"))
        .into_iter()
        .map(|(path, _)| path)
        .filter(|path| path.extension().is_some_and(|ext| ext == "tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}
