use spookery_engine::testing::replay_world;
use std::fs;

use cucumber::{given, then, when};
use serde_json::Value;

use crate::World;

use super::host;

#[given(expr = "an empty directory")]
fn an_empty_directory(world: &mut World) {
    world.pack = Some(crate::support::create_fresh_dir("empty"));
}

#[when(expr = "the operator runs quick verify")]
async fn the_operator_runs_quick_verify(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["verify", "--quick", pack.to_str().unwrap()]).await;
}

#[when(expr = "the pack is copied before the round")]
fn the_pack_is_copied_before_the_round(world: &mut World) {
    let pack = host::find_pack(world);
    let dest = crate::support::create_fresh_dir("from");
    crate::support::copy_dir(pack, &dest);
    world.scratch = dest.display().to_string();
}

#[when(expr = "the replay base is removed")]
fn the_base_is_removed(world: &mut World) {
    let path = host::find_pack(world).join("state/journal/base.yaml");
    if path.is_file() {
        fs::remove_file(&path).unwrap_or_else(|err| panic!("remove base: {err}"));
    }
}

#[when(expr = "the operator runs verify from that copy")]
async fn the_operator_runs_verify_from_that_copy(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let from = world.scratch.clone();
    host::run(world, &["verify", pack.to_str().unwrap(), "--from", &from]).await;
    let _ = fs::remove_dir_all(&from);
}

#[given(expr = "a docks table that has played {int} rounds")]
fn a_docks_table_that_has_played_n_rounds(world: &mut World, count: usize) {
    let pack = crate::support::copy_pack("docks", "played");
    let mut session = spookery_engine::testing::resume(&pack);
    for _ in 0..count {
        let wall = session.world().last_round_at.clone();
        session
            .play(&spookery_engine::Presence::default(), &wall)
            .unwrap_or_else(|err| panic!("round: {err}"));
    }
    world.pack = Some(pack);
}

#[when(expr = "the operator plays {int} rounds")]
async fn the_operator_plays_n_rounds(world: &mut World, count: usize) {
    let pack = host::find_pack(world).to_path_buf();
    let arg = pack.to_str().unwrap().to_string();
    for _ in 0..count {
        host::run(world, &["round", &arg]).await;
        assert_eq!(world.code, Some(0), "{}", world.stderr);
    }
}

#[when(expr = "two players play, a GM commits one round, and the players leave")]
async fn two_players_play_a_round(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    host::seat_actor(world, &pack, "rowan").await;
    host::seat_actor(world, &pack, "harbormouse").await;
    let _ = host::send_actor_line(world, "rowan", "wait", "\"kind\":").await;
    let _ = host::send_actor_line(world, "harbormouse", "wait", "\"kind\":").await;
    host::seat_gm(world).await;
    let _ = host::send_actor_line(world, "rowan", "wait", "\"kind\":").await;
    let _ = host::send_gm_tool_call(world, 7, "commit", r#"{"include_round":true}"#).await;
    host::close_actor(world, "harbormouse").await;
    host::wait_players(world, 1).await;
    host::close_actor(world, "rowan").await;
    host::wait_players(world, 0).await;
    host::stop(world);
}

#[when(expr = "a seated player's host is killed and restarted")]
async fn a_seated_players_host_is_killed_and_restarted(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    host::seat_actor(world, &pack, "rowan").await;
    host::wait_players(world, 1).await;
    host::find_live_mut(world).process.take();
    host::stop(world);
    host::listen(world, &pack).await;
    host::wait_players(world, 0).await;
    host::stop(world);
}

#[when(expr = "a queued intent the round never had is written into its record")]
fn a_queued_intent_is_written_into_a_round_record(world: &mut World) {
    let mut scratch = String::new();
    edit_round(world, |round| {
        let intents = round["intents"]
            .as_array_mut()
            .unwrap_or_else(|| panic!("no intents"));
        assert!(intents.is_empty(), "a plain round queued {intents:?}");
        intents.push(serde_json::json!({
            "id": "written-in",
            "round_index": 1,
            "actor": "rowan",
            "source": "player",
            "verb": "take",
            "target": { "item": "lamp_oil" },
            "args": {},
            "rationale_code": "",
        }));
        let rev = round["state_rev_after"].as_u64().unwrap();
        let index = round["round_index"].as_u64().unwrap();
        scratch = format!("state_rev {rev} round {index}");
    });
    world.scratch = scratch;
}

#[when(expr = "the pack bytes are remembered")]
fn the_pack_bytes_are_remembered(world: &mut World) {
    world.before = host::read_files(host::find_pack(world));
}

#[then(expr = "stdout says the save was verified")]
fn stdout_says_the_save_was_verified(world: &mut World) {
    let rev = replay_world(host::find_pack(world)).state_rev;
    assert!(
        world.stdout.contains("verified ") && world.stdout.contains("records, state_rev "),
        "{}",
        world.stdout
    );
    assert!(
        world.stdout.contains(&format!("state_rev {rev}")),
        "stdout {} live {rev}",
        world.stdout
    );
}

#[then(expr = "stderr names that record")]
fn stderr_names_that_record(world: &mut World) {
    assert!(
        world.stderr.contains(world.scratch.trim()),
        "missing {}\n{}",
        world.scratch,
        world.stderr
    );
}

#[then(expr = "stderr names the first differing save line")]
fn stderr_names_the_first_differing_save_line(world: &mut World) {
    let names_a_line = world
        .stderr
        .split("save.yaml:")
        .skip(1)
        .any(|rest| rest.starts_with(|ch: char| ch.is_ascii_digit()));
    assert!(names_a_line, "{}", world.stderr);
}

#[when(expr = "the round record's round_index is a string")]
fn the_round_index_is_a_string(world: &mut World) {
    edit_round(world, |round| {
        round["round_index"] = Value::String("no".to_string());
    });
}

#[when(expr = "the round record gains an unknown key")]
fn the_round_record_gains_an_unknown_key(world: &mut World) {
    edit_round(world, |round| {
        round["surplus"] = Value::Bool(true);
    });
    world.scratch = "surplus".to_string();
}

#[when(expr = "one effect kind is need")]
fn one_effect_kind_is_need(world: &mut World) {
    let mut scratch = String::new();
    edit_round(world, |round| {
        let effects = round["effects"]
            .as_array_mut()
            .unwrap_or_else(|| panic!("no effects"));
        if effects.is_empty() {
            effects.push(serde_json::json!({
                "kind": "need",
                "as": "mira",
                "intent": "i",
            }));
        } else {
            effects[0]["kind"] = Value::String("need".to_string());
        }
        let rev = round["state_rev_after"].as_u64().unwrap();
        let index = round["round_index"].as_u64().unwrap();
        scratch = format!("state_rev {rev} round {index}");
    });
    world.scratch = scratch;
}

#[then(expr = "stderr names the round record and the field round_index")]
fn stderr_names_the_round_field(world: &mut World) {
    assert!(world.stderr.contains("bundle-"), "{}", world.stderr);
    assert!(world.stderr.contains("round_index"), "{}", world.stderr);
    assert!(world.stderr.contains("invalid type"), "{}", world.stderr);
    assert!(
        world.stderr.contains("line") && world.stderr.contains("column"),
        "{}",
        world.stderr
    );
    assert!(!world.stderr.contains("is missing"), "{}", world.stderr);
}

#[then(expr = "stderr names that unknown key")]
fn stderr_names_that_unknown_key(world: &mut World) {
    assert!(
        world.stderr.contains(&world.scratch),
        "missing {}\n{}",
        world.scratch,
        world.stderr
    );
    assert!(world.stderr.contains("bundle-"), "{}", world.stderr);
}

#[then(expr = "stderr names that record and says UNKNOWN_EFFECT")]
fn stderr_names_the_record_and_unknown_effect(world: &mut World) {
    assert!(world.stderr.contains("UNKNOWN_EFFECT"), "{}", world.stderr);
    assert!(
        world.stderr.contains("bundle-") || world.stderr.contains(world.scratch.trim()),
        "{}",
        world.stderr
    );
}

#[then(expr = "each journal record parses back to the bytes that were written")]
fn each_journal_record_parses_back(world: &mut World) {
    let pack = host::find_pack(world);
    let entries = spookery_engine::testing::journal::read_verified(pack).unwrap_or_else(|error| {
        panic!("{}: {}", error.file, error.detail);
    });
    let rounds = entries
        .iter()
        .filter(|entry| entry.round_index().is_some())
        .count();
    assert!(rounds >= 3, "rounds {rounds}");
    for entry in &entries {
        let key = spookery_engine::testing::journal::format_record_key(entry);
        let path = spookery_engine::testing::journal::find_bundle(pack, &key)
            .unwrap_or_else(|err| panic!("{}", err.detail));
        let again = spookery_engine::testing::journal::emit_record(entry);
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.lines().any(|line| line == again.trim_end()),
            "{key}: {again}"
        );
    }
}

pub(super) fn edit_round(world: &mut World, edit: impl FnOnce(&mut Value)) {
    let path = spookery_engine::testing::journal::find_bundle(host::find_pack(world), "round-0001")
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let text = fs::read_to_string(&path).unwrap();
    let line = text
        .lines()
        .find(|l| serde_json::from_str::<Value>(l).unwrap()["round_index"] == 1)
        .unwrap();
    let mut round: Value = serde_json::from_str(line).unwrap();
    edit(&mut round);
    let next = serde_json::to_string(&round).unwrap();
    let rewritten = text.replacen(line, &next, 1);
    assert_ne!(rewritten, text);
    fs::write(&path, rewritten).unwrap();
}

#[given(expr = "checkpoints are taken every {int} rounds")]
fn checkpoints_are_taken_every_n_rounds(world: &mut World, every: u64) {
    let pack = host::find_pack(world);
    let path = pack.join("pack.yaml");
    let mut text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read pack.yaml: {err}"));
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("checkpoint_every: {every}\n"));
    fs::write(&path, text).unwrap();
    spookery_engine::testing::match_save_to_pack(pack);
}

#[when(expr = "the live bundle gains a torn end")]
fn the_live_bundle_gains_a_torn_end(world: &mut World) {
    let pack = host::find_pack(world);
    let path = spookery_engine::testing::journal::find_live_bundle(pack)
        .unwrap_or_else(|| panic!("no live bundle"));
    let entries = spookery_engine::testing::journal::read_records(pack)
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let last = entries
        .iter()
        .rev()
        .find(|entry| entry.changes_state())
        .unwrap_or_else(|| panic!("no round"));
    world.mark = last.state_rev_after() as usize;
    world.scratch = spookery_engine::testing::journal::read_state_hash(last).to_string();
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend(br#"{"torn":"#);
    fs::write(&path, bytes).unwrap();
}

#[when(expr = "the table is opened again")]
fn the_table_is_opened_again(world: &mut World) {
    resume_as_writer(host::find_pack(world));
}

/// Take the lock the way a host does, which recovers a crashed pack, then resume it.
fn resume_as_writer(pack: &std::path::Path) {
    let lock = spookery_engine::lock::take(pack).unwrap_or_else(|err| panic!("lock: {err}"));
    spookery_engine::Session::resume(pack, lock).unwrap_or_else(|err| panic!("resume: {err}"));
}

#[then(expr = "the torn end is gone")]
fn the_torn_end_is_gone(world: &mut World) {
    let path = spookery_engine::testing::journal::find_live_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no live bundle"));
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.ends_with('\n'), "{text}");
    assert!(!text.contains("{\"torn\":"), "{text}");
}

#[then(expr = "the opened state matches the last complete record")]
fn the_opened_state_matches_the_last_complete_record(world: &mut World) {
    let report = spookery_engine::testing::replay_pack(host::find_pack(world))
        .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(report.state_rev, world.mark as u64);
    assert_eq!(
        spookery_engine::testing::journal::compute_blake2s_tagged(&report.now_yaml),
        world.scratch
    );
}

#[when(expr = "one record in a closed bundle is changed")]
fn one_record_in_a_closed_bundle_is_changed(world: &mut World) {
    let pack = host::find_pack(world);
    let bundles = spookery_engine::testing::journal::list_bundles(pack)
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let (bundle, path) = bundles
        .into_iter()
        .find(|(bundle, _)| bundle.ends_with(".gz"))
        .unwrap_or_else(|| panic!("no closed bundle"));
    let uncompressed = gunzip_file(&path);
    let text = String::from_utf8(uncompressed).unwrap_or_else(|err| panic!("{err}"));
    let next = spookery_engine::testing::journal::gzip_bytes(&change_payload(&text))
        .unwrap_or_else(|err| panic!("gzip: {err}"));
    fs::write(&path, next).unwrap();
    world.scratch = bundle;
}

#[when(expr = "one record in the live bundle is changed")]
fn one_record_in_the_live_bundle_is_changed(world: &mut World) {
    let pack = host::find_pack(world);
    let path = spookery_engine::testing::journal::find_live_bundle(pack)
        .unwrap_or_else(|| panic!("no live bundle"));
    let bundle = path
        .file_name()
        .and_then(|file| file.to_str())
        .unwrap_or("bundle")
        .to_string();
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read: {err}"));
    fs::write(&path, change_payload(&text)).unwrap();
    world.scratch = bundle;
}

/// Change a value the chain hash covers, not the stored hash itself.
fn change_payload(text: &str) -> Vec<u8> {
    let needle = "\"world_time_before\":";
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("no world_time_before\n{text}"))
        + needle.len();
    let mut bytes = text.as_bytes().to_vec();
    bytes[at] = if bytes[at] == b'9' { b'8' } else { b'9' };
    bytes
}

#[when(expr = "every closed bundle is made unreadable")]
fn every_closed_bundle_is_made_unreadable(world: &mut World) {
    let bundles = spookery_engine::testing::journal::list_bundles(host::find_pack(world))
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let closed: Vec<_> = bundles
        .into_iter()
        .filter(|(bundle, _)| bundle.ends_with(".gz"))
        .collect();
    assert!(!closed.is_empty(), "no closed bundle");
    for (_bundle, path) in closed {
        fs::write(&path, b"not a gzip bundle").unwrap();
    }
}

#[then(expr = "the table still opens")]
fn the_table_still_opens(world: &mut World) {
    resume_as_writer(host::find_pack(world));
}

#[then(expr = "stderr names that bundle")]
fn stderr_names_that_bundle(world: &mut World) {
    assert!(
        world.stderr.contains(world.scratch.trim()),
        "missing {}\n{}",
        world.scratch,
        world.stderr
    );
}

#[when(expr = "the save snapshot is removed")]
fn the_save_snapshot_is_removed(world: &mut World) {
    let path = host::find_pack(world).join("state/save.yaml");
    assert!(path.is_file(), "no save");
    fs::remove_file(&path).unwrap();
}

/// A directory where the save was, so reading it fails on every platform.
fn make_unreadable(save: &std::path::Path) {
    fs::remove_file(save).unwrap_or_else(|err| panic!("remove save: {err}"));
    fs::create_dir(save).unwrap_or_else(|err| panic!("save dir: {err}"));
}

#[when(expr = "the save cannot be read")]
fn the_save_cannot_be_read(world: &mut World) {
    make_unreadable(&host::find_pack(world).join("state/save.yaml"));
}

#[when(expr = "the replay base cannot be read")]
fn the_base_cannot_be_read(world: &mut World) {
    make_unreadable(&host::find_pack(world).join("state/journal/base.yaml"));
}

#[when(expr = "the copied save cannot be read")]
fn the_copied_save_cannot_be_read(world: &mut World) {
    make_unreadable(&std::path::Path::new(&world.scratch).join("state/save.yaml"));
}

#[when(expr = "the operator rebuilds the save")]
fn the_operator_rebuilds_the_save(world: &mut World) {
    resume_as_writer(host::find_pack(world));
}

#[then(expr = "the save hash matches the latest checkpoint")]
fn the_save_hash_matches_the_latest_checkpoint(world: &mut World) {
    let pack = host::find_pack(world);
    let entries = spookery_engine::testing::journal::read_records(pack)
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let checkpoint = spookery_engine::testing::journal::find_latest_checkpoint(&entries)
        .unwrap_or_else(|| panic!("no checkpoint"));
    let save = fs::read(pack.join("state/save.yaml")).unwrap();
    assert_eq!(
        spookery_engine::testing::journal::compute_blake2s_tagged(&save),
        checkpoint.state_hash
    );
}

#[when(expr = "the operator plays a round")]
async fn the_operator_plays_a_round(world: &mut World) {
    the_operator_plays_n_rounds(world, 1).await;
}

#[when(expr = "the closed bundle is expanded back to uncompressed JSONL")]
fn the_closed_bundle_is_expanded_back_to_uncompressed_jsonl(world: &mut World) {
    let (bundle, path) = find_closed_bundle(world);
    let uncompressed = gunzip_file(&path);
    fs::write(
        path.with_file_name(bundle.trim_end_matches(".gz")),
        uncompressed,
    )
    .unwrap();
    fs::remove_file(&path).unwrap();
}

#[when(expr = "the closed bundle is copied back beside its gzip")]
fn the_closed_bundle_is_copied_back_beside_its_gzip(world: &mut World) {
    let (bundle, path) = find_closed_bundle(world);
    let uncompressed = gunzip_file(&path);
    fs::write(
        path.with_file_name(bundle.trim_end_matches(".gz")),
        uncompressed,
    )
    .unwrap();
    assert!(path.is_file(), "gzip removed");
}

#[when(expr = "the save is kept")]
fn the_save_is_kept(world: &mut World) {
    let save = host::find_pack(world).join("state/save.yaml");
    world.scratch = fs::read_to_string(save).unwrap_or_else(|err| panic!("read save: {err}"));
}

/// Leave the journal as a commit whose `save.yaml` and snapshot did not land.
#[when(expr = "the checkpoint's save and snapshot are rolled back")]
fn the_checkpoints_save_and_snapshot_are_rolled_back(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let entries = spookery_engine::testing::journal::read_records(&pack)
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let checkpoint = spookery_engine::testing::journal::find_latest_checkpoint(&entries)
        .unwrap_or_else(|| panic!("no checkpoint"));
    let snap = pack
        .join("state/checkpoints")
        .join(format!("{}.yaml", checkpoint.state_rev));
    fs::remove_file(snap).unwrap_or_else(|err| panic!("remove snapshot: {err}"));
    fs::write(pack.join("state/save.yaml"), &world.scratch).unwrap();
    the_closed_bundle_is_expanded_back_to_uncompressed_jsonl(world);
}

#[then(expr = "the live bundle is {word}")]
fn the_live_bundle_is(world: &mut World, expected: String) {
    let path = spookery_engine::testing::journal::find_live_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no live bundle"));
    let bundle = path
        .file_name()
        .and_then(|file| file.to_str())
        .unwrap_or("");
    assert_eq!(bundle, expected);
}

#[then(expr = "{word} is closed")]
fn the_bundle_is_closed(world: &mut World, bundle: String) {
    let journal = host::find_pack(world).join("state/journal");
    assert!(journal.join(format!("{bundle}.gz")).is_file(), "no gzip");
    assert!(
        !journal.join(&bundle).exists(),
        "uncompressed bundle still open"
    );
}

#[then(expr = "the uncompressed bundle file is gone")]
fn the_uncompressed_bundle_file_is_gone(world: &mut World) {
    let journal = host::find_pack(world).join("state/journal");
    let mut uncompressed = Vec::new();
    for entry in fs::read_dir(&journal).unwrap_or_else(|err| panic!("read journal: {err}")) {
        let entry = entry.unwrap();
        let bundle = entry.file_name();
        let bundle = bundle.to_string_lossy().into_owned();
        if bundle.ends_with(".jsonl") {
            uncompressed.push(bundle);
        }
    }
    assert!(uncompressed.is_empty(), "{uncompressed:?}");
}

fn find_closed_bundle(world: &World) -> (String, std::path::PathBuf) {
    let bundles = spookery_engine::testing::journal::list_bundles(host::find_pack(world))
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let mut closed: Vec<_> = bundles
        .into_iter()
        .filter(|(bundle, _)| bundle.ends_with(".gz"))
        .collect();
    assert_eq!(closed.len(), 1, "{closed:?}");
    closed.pop().unwrap()
}

fn gunzip_file(path: &std::path::Path) -> Vec<u8> {
    let compressed = fs::read(path).unwrap_or_else(|err| panic!("read gzip: {err}"));
    spookery_engine::testing::journal::gunzip_bytes(&compressed)
        .unwrap_or_else(|err| panic!("gunzip: {err}"))
}

#[when(expr = "the first closed checkpoint snapshot is changed")]
fn the_first_closed_checkpoint_snapshot_is_changed(world: &mut World) {
    let dir = host::find_pack(world).join("state/checkpoints");
    let first = fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("read checkpoints: {err}"))
        .filter_map(|entry| {
            entry
                .ok()?
                .path()
                .file_stem()?
                .to_str()?
                .parse::<u64>()
                .ok()
        })
        .min()
        .unwrap_or_else(|| panic!("no checkpoint snapshot"));
    let path = dir.join(format!("{first}.yaml"));
    let mut text = fs::read(&path).unwrap();
    text.extend_from_slice(b"# changed\n");
    fs::write(&path, text).unwrap();
    world.scratch = "bundle-0000.jsonl.gz: state hash differed".into();
}
