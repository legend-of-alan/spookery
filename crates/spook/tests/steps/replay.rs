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

#[when(expr = "a row in round 1's line is changed")]
fn a_row_in_round_1s_line_is_changed(world: &mut World) {
    let mut scratch = String::new();
    edit_round_1_line(world, |line, record| {
        let world_time = line["rows"]["world_time"]
            .as_u64()
            .unwrap_or_else(|| panic!("{line}"));
        line["rows"]["world_time"] = Value::from(world_time + 1);
        let rev = record.state_rev_after();
        scratch = format!("state_rev {rev} round 1: state_hash differed");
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

#[when(expr = "the round record's presence_players is a string")]
fn the_presence_players_is_a_string(world: &mut World) {
    edit_round_1_line(world, |line, _| {
        line["rounds"][0]["presence_players"] = Value::String("no".to_string());
    });
}

#[when(expr = "the round record gains an unknown key")]
fn the_round_record_gains_an_unknown_key(world: &mut World) {
    edit_round_1_line(world, |line, _| {
        line["rounds"][0]["surplus"] = Value::Bool(true);
    });
    world.scratch = "surplus".to_string();
}

#[then(expr = "stderr names the round record and the field presence_players")]
fn stderr_names_the_round_field(world: &mut World) {
    assert!(world.stderr.contains("bundle-"), "{}", world.stderr);
    assert!(
        world.stderr.contains("presence_players"),
        "{}",
        world.stderr
    );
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

/// Edit the stored journal line that holds round 1, and keep each line's check. `edit` gets
/// the line as JSON and the record it reads back as.
pub(super) fn edit_round_1_line(
    world: &mut World,
    edit: impl FnOnce(&mut Value, &spookery_engine::testing::journal::Record),
) {
    use spookery_engine::testing::journal;
    let pack = host::find_pack(world);
    let path =
        journal::find_bundle(pack, "round-0001").unwrap_or_else(|err| panic!("{}", err.detail));
    let records = journal::read_records(pack).unwrap_or_else(|err| panic!("{}", err.detail));
    let record = records
        .iter()
        .find(|record| matches!(record, journal::Record::Change(line) if line.rounds.first().is_some_and(|round| round.round_index == 1)))
        .unwrap_or_else(|| panic!("no line holds round 1"));
    let mut edit = Some(edit);
    journal::edit_open_text(&path, |text| {
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        let at = lines
            .iter()
            .position(|stored| stored.contains("\"start\""))
            .unwrap_or_else(|| panic!("no first line\n{text}"));
        let mut line: Value = serde_json::from_str(&lines[at]).unwrap();
        (edit.take().unwrap())(&mut line, record);
        let next = serde_json::to_string(&line).unwrap();
        assert_ne!(next, lines[at]);
        lines[at] = next;
        lines.iter().map(|stored| format!("{stored}\n")).collect()
    });
}

#[given(expr = "checkpoints are taken every {int} rounds")]
fn checkpoints_are_taken_every_n_rounds(world: &mut World, every: u64) {
    crate::support::set_pack_rounds(host::find_pack(world), "checkpoint_every", every);
}

#[when(expr = "the open bundle gains a torn end")]
fn the_open_bundle_gains_a_torn_end(world: &mut World) {
    let pack = host::find_pack(world);
    let path = spookery_engine::testing::journal::find_open_bundle(pack)
        .unwrap_or_else(|| panic!("no open bundle"));
    let entries = spookery_engine::testing::journal::read_records(pack)
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let last = entries
        .iter()
        .rev()
        .find(|entry| entry.changes_state())
        .unwrap_or_else(|| panic!("no round"));
    world.mark = last.state_rev_after() as usize;
    let check = spookery_engine::testing::journal::read_check(last);
    world.scratch = format!("{}|{check}", last.chain());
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
    spookery_engine::startup::resume(pack, lock).unwrap_or_else(|err| panic!("resume: {err}"));
}

#[then(expr = "the torn end is gone")]
fn the_torn_end_is_gone(world: &mut World) {
    let path = spookery_engine::testing::journal::find_open_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no open bundle"));
    let bytes = fs::read(&path).unwrap();
    assert!(!bytes.ends_with(br#"{"torn":"#), "{bytes:?}");
    let text = spookery_engine::testing::journal::read_open_text(&path);
    assert!(text.ends_with('\n'), "{text}");
}

#[then(expr = "the opened state matches the last complete record")]
fn the_opened_state_matches_the_last_complete_record(world: &mut World) {
    let report = spookery_engine::testing::replay_pack(host::find_pack(world))
        .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(report.state_rev, world.mark as u64);
    let (chain, check) = world.scratch.split_once('|').unwrap();
    let state_hash = spookery_engine::testing::journal::compute_blake2s_tagged(&report.now_yaml);
    assert_eq!(
        spookery_engine::testing::journal::compute_check(chain, &state_hash),
        check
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

#[when(expr = "one record in the open bundle is changed")]
fn one_record_in_the_open_bundle_is_changed(world: &mut World) {
    let pack = host::find_pack(world);
    let path = spookery_engine::testing::journal::find_open_bundle(pack)
        .unwrap_or_else(|| panic!("no open bundle"));
    let bundle = path
        .file_name()
        .and_then(|file| file.to_str())
        .unwrap_or("bundle")
        .to_string();
    let records = spookery_engine::testing::journal::read_bundle(&path);
    let mut at = None;
    spookery_engine::testing::journal::edit_open_text(&path, |text| {
        let changed = change_payload(&text);
        at = text
            .find("\"world_time\":")
            .map(|end| text[..end].matches('\n').count());
        String::from_utf8(changed).unwrap()
    });
    let at = at.unwrap_or_else(|| panic!("no line holds world_time"));
    let spookery_engine::testing::journal::Record::Change(line) = &records[at] else {
        panic!("{bundle} line {at} is not a change line");
    };
    let round = line.rounds.last().map(|round| round.round_index);
    let round = round.unwrap_or_else(|| panic!("{bundle} line {at} holds no round"));
    let state_rev = line.state_rev_after;
    world.scratch = format!("state_rev {state_rev} round {round}: state_hash differed");
}

/// Change a value the chain hash covers, not the stored hash itself.
fn change_payload(text: &str) -> Vec<u8> {
    let needle = "\"world_time\":";
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("no world_time\n{text}"))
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

#[when(expr = "the closed bundle is written back as the open bundle")]
fn the_closed_bundle_is_written_back_as_the_open_bundle(world: &mut World) {
    let (_, path) = find_closed_bundle(world);
    spookery_engine::testing::journal::write_closed_as_open(host::find_pack(world), &path);
    fs::remove_file(&path).unwrap();
}

#[when(expr = "the closed bundle is copied back beside its gzip as an open bundle")]
fn the_closed_bundle_is_copied_back_beside_its_gzip(world: &mut World) {
    let (_, path) = find_closed_bundle(world);
    spookery_engine::testing::journal::write_closed_as_open(host::find_pack(world), &path);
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
    the_closed_bundle_is_written_back_as_the_open_bundle(world);
}

#[then(expr = "{word} is closed")]
fn the_bundle_is_closed(world: &mut World, bundle: String) {
    let journal = host::find_pack(world).join("state/journal");
    let closed = bundle.replace(".frames", ".jsonl.gz");
    assert!(journal.join(closed).is_file(), "no gzip");
    assert!(!journal.join(&bundle).exists(), "open bundle still there");
}

#[then(expr = "the open bundle file is gone")]
fn the_open_bundle_file_is_gone(world: &mut World) {
    let journal = host::find_pack(world).join("state/journal");
    let mut open_bundles = Vec::new();
    for entry in fs::read_dir(&journal).unwrap_or_else(|err| panic!("read journal: {err}")) {
        let entry = entry.unwrap();
        let bundle = entry.file_name();
        let bundle = bundle.to_string_lossy().into_owned();
        if bundle.ends_with(".frames") {
            open_bundles.push(bundle);
        }
    }
    assert!(open_bundles.is_empty(), "{open_bundles:?}");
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
