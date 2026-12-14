use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;

use cucumber::{given, then, when};

use spookery_engine::testing::{
    copy_pack, journal, lock_write, match_save_to_pack, set_read_wait_handler,
};
use spookery_engine::{emit_save, lock};

use crate::{World, Writer};

fn hold(world: &mut World, pack: PathBuf) {
    let lock = lock::take(&pack).unwrap_or_else(|err| panic!("lock {}: {err}", pack.display()));
    let session = spookery_engine::startup::resume(&pack, lock)
        .unwrap_or_else(|err| panic!("resume {}: {err}", pack.display()));
    world.writer = Some(Writer { session });
    world.pack = Some(pack);
}

fn find_writer(world: &World) -> &spookery_engine::Session {
    &world
        .writer
        .as_ref()
        .expect("no writer holds the pack")
        .session
}

fn commit_writer_round(world: &mut World) {
    let session = &mut world
        .writer
        .as_mut()
        .expect("no writer holds the pack")
        .session;
    let round_index = session.world().round_index + 1;
    spookery_engine::testing::commit_round(session, round_index);
}

fn peek_digest(pack: &Path) -> Result<String, String> {
    spookery_engine::peek_digest(pack).map_err(|err| err.to_string())
}

/// What `reader` gives for `pack`: the digest status prints, or the `state_rev` verify or quick
/// verify reached.
fn run_reader(reader: &str, pack: &Path) -> Result<String, String> {
    let verified = match reader {
        "status" => return peek_digest(pack),
        "verify" => spookery_engine::verification::journal::run(pack, None),
        "quick verify" => spookery_engine::verification::journal::run_quick(pack),
        _ => panic!("unknown reader {reader}"),
    };
    let report = verified.map_err(|err| err.to_string())?;
    Ok(report.state_rev.to_string())
}

/// What the reader thread reports to the step, in the order it happens.
enum ReadEvent {
    /// The reader found the write guard held and is waiting for it.
    Waiting,
    /// The reader returned this text or error.
    Done(Result<String, String>),
}

/// Hold the write guard while the disk is `halfway`, start `reader`, then `end` and drop it
/// once the reader is waiting on the guard. `reader_text` gets what the reader gave.
fn read_during(world: &mut World, reader: &str, halfway: impl FnOnce(), end: impl FnOnce()) {
    let pack = world.pack().to_path_buf();
    let write = lock_write(find_writer(world)).unwrap_or_else(|err| panic!("write guard: {err}"));
    halfway();
    let (read_tx, read_rx) = mpsc::channel();
    let waiting_tx = read_tx.clone();
    set_read_wait_handler(&pack, move || {
        let _ = waiting_tx.send(ReadEvent::Waiting);
    });
    let reader_result = thread::scope(|scope| {
        scope.spawn(|| read_tx.send(ReadEvent::Done(run_reader(reader, &pack))));
        let Ok(ReadEvent::Waiting) = read_rx.recv() else {
            panic!("{reader} returned without waiting on the write guard, so it read the half-written pack");
        };
        end();
        drop(write);
        match read_rx.recv() {
            Ok(ReadEvent::Done(reader_result)) => reader_result,
            _ => panic!("{reader} sent no result"),
        }
    });
    world.reader_text = reader_result.unwrap_or_else(|err| panic!("{reader}: {err}"));
}

#[given(expr = "the writer holds a docks pack")]
fn the_writer_holds_a_docks_pack(world: &mut World) {
    hold(world, copy_pack("docks", "read-lock"));
}

#[given(expr = "the writer holds a docks pack that checkpoints every round")]
fn the_writer_holds_a_checkpointing_pack(world: &mut World) {
    let pack = copy_pack("docks", "read-lock-checkpoint");
    let path = pack.join("pack.yaml");
    let mut text = fs::read_to_string(&path).unwrap();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("checkpoint_every: 1\n");
    fs::write(&path, text).unwrap();
    match_save_to_pack(&pack);
    hold(world, pack);
}

#[when(
    regex = r"^(status|verify|quick verify) reads while the writer is halfway through appending a round$"
)]
fn reader_reads_mid_append(world: &mut World, reader: String) {
    let pack = world.pack().to_path_buf();
    let before = journal::find_open_bundle(&pack)
        .map(|path| fs::read(path).unwrap().len())
        .unwrap_or(0);
    commit_writer_round(world);
    let bundle = journal::find_open_bundle(&pack).expect("the round is in an open bundle");
    let full = fs::read(&bundle).unwrap();
    let torn = &full[..before + (full.len() - before) / 2];
    read_during(
        world,
        &reader,
        || fs::write(&bundle, torn).unwrap(),
        || fs::write(&bundle, &full).unwrap(),
    );
}

#[when(
    regex = r"^(status|verify|quick verify) reads while the writer is halfway through publishing a checkpoint$"
)]
fn reader_reads_mid_checkpoint(world: &mut World, reader: String) {
    let pack = world.pack().to_path_buf();
    let save = pack.join("state/save.yaml");
    let before = fs::read(&save).unwrap();
    commit_writer_round(world);
    let snap = pack.join(format!(
        "state/checkpoints/{}.yaml",
        find_writer(world).world().state_rev
    ));
    let after = fs::read(&save).unwrap();
    read_during(
        world,
        &reader,
        || {
            fs::write(&save, &before).unwrap();
            fs::remove_file(&snap).unwrap();
        },
        || {
            fs::write(&save, &after).unwrap();
            fs::write(&snap, &after).unwrap();
        },
    );
}

/// With no write in progress, the tip is the writer's round and its text is the truth.
#[then(expr = "status prints the round the writer committed")]
fn status_prints_the_committed_round(world: &mut World) {
    let pack = world.pack();
    let ecs_world = find_writer(world).world();
    assert!(ecs_world.state_rev > 0, "the writer committed nothing");
    let tip = spookery_engine::peek(pack).unwrap_or_else(|err| panic!("peek: {err}"));
    assert_eq!(
        emit_save(tip.world()).unwrap(),
        emit_save(ecs_world).unwrap()
    );
    let text = peek_digest(pack).unwrap_or_else(|err| panic!("status: {err}"));
    assert!(text.contains("meter "), "{text}");
    assert_eq!(world.reader_text, text);
}

#[then(regex = r"^(?:verify|quick verify) reports the round the writer committed$")]
fn verify_reports_the_committed_round(world: &mut World) {
    let state_rev = find_writer(world).world().state_rev;
    assert!(state_rev > 0, "the writer committed nothing");
    assert_eq!(world.reader_text, state_rev.to_string());
}

#[given(expr = "a second handle to the lock file stays open, like a child that has not exec'd yet")]
fn a_second_handle_stays_open(world: &mut World) {
    world.lock_clone = Some(spookery_engine::testing::clone_lock_file(find_writer(
        world,
    )));
}

#[when(expr = "the writer drops its lock")]
fn the_writer_drops_its_lock(world: &mut World) {
    world.writer = None;
}

#[then(expr = "a new writer can lock the pack")]
fn a_new_writer_can_lock_the_pack(world: &mut World) {
    if let Err(err) = lock::take(world.pack()) {
        panic!("lock::take: {err}");
    }
}
