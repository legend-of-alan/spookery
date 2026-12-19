//! What a host that stops before a round, or leaves temp files behind, writes to the pack.

use cucumber::{then, when};

use std::fs;
use std::path::PathBuf;

use spookery_engine::ecs;
use spookery_engine::testing::{self as support, resume};

use super::pack_copy::write_text;
use super::rounds::count_lamp_oil;
use crate::{build_rowan_presence, World};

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

#[when(expr = "the session is opened again")]
fn the_session_is_opened_again(world: &mut World) {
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
    let left: Vec<PathBuf> = support::read_files(&world.pack().join("state"))
        .into_iter()
        .map(|(path, _)| path)
        .filter(|path| path.extension().is_some_and(|ext| ext == "tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}
