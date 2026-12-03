//! A copied docks pack on disk: writing and reading its files, and what a host that stops or
//! leaves temp files behind commits to it.

use cucumber::{given, then, when};

use std::fs;
use std::path::{Path, PathBuf};

use spookery_engine::testing::{self as support, resume};
use spookery_engine::{component, ecs, entity, Save};

use crate::{build_rowan_presence, World};

/// Write `text` to `file_path`, making its folders first.
pub(crate) fn write_text(file_path: &Path, text: &str) {
    if let Some(parent) = file_path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|err| panic!("mkdir {}: {err}", parent.display()));
    }
    fs::write(file_path, text).unwrap_or_else(|err| panic!("write {}: {err}", file_path.display()));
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
                let relative_path = path.strip_prefix(root).unwrap().to_path_buf();
                out.push((relative_path, fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

/// The lamp oil on the Docks Shop's shelf.
pub(crate) fn count_lamp_oil(world: &ecs::World<Save>) -> u32 {
    let shop = entity::Id::Place("docks_shop".into());
    let items = world.reader().get::<component::Item>(&shop);
    *items.get("lamp_oil").expect("lamp_oil missing")
}

#[given(expr = "a docks table")]
fn a_docks_table(world: &mut World) {
    let pack = support::copy_pack("docks", "crash");
    world.save_before = fs::read_to_string(pack.join("state/save.yaml")).unwrap();
    world.pack = Some(pack);
}

#[when(expr = "a player queues take lamp_oil and the host stops before a round")]
fn a_player_queues_take_and_the_host_stops(world: &mut World) {
    let mut session = resume(world.pack());
    session
        .queue_player_verb(
            &build_rowan_presence(),
            &"rowan".into(),
            "take",
            Some("lamp_oil"),
        )
        .unwrap();
    assert_eq!(session.queued_intents().len(), 1);
}

#[when(expr = "a save.yaml.tmp and a bundle-0000.jsonl.gz.tmp are left under state\\/")]
fn stray_temp_files_are_left(world: &mut World) {
    let state_dir = world.pack().join("state");
    write_text(&state_dir.join("save.yaml.tmp"), "half");
    write_text(&state_dir.join("journal/bundle-0000.jsonl.gz.tmp"), "half");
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

#[then(expr = "the next session opens at the same state_rev with the same lamp oil")]
fn the_next_session_opens_at_the_same_state(world: &mut World) {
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

/// The entries of `files` outside `state/`.
fn list_files_outside_state(files: &[(PathBuf, Vec<u8>)]) -> Vec<&(PathBuf, Vec<u8>)> {
    let outside = files.iter().filter(|(path, _)| !path.starts_with("state"));
    outside.collect()
}

#[then(expr = "no pack file changed")]
fn no_pack_file_changed(world: &mut World) {
    assert_eq!(read_files(world.pack()), world.pack_files_before);
}

#[then(expr = "no file outside state\\/ changed")]
fn no_file_outside_state_changed(world: &mut World) {
    let files_now = read_files(world.pack());
    assert_eq!(
        list_files_outside_state(&files_now),
        list_files_outside_state(&world.pack_files_before)
    );
}
