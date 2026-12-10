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
    world.pack_before_round_dir = dest;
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
    let from = world.pack_before_round_dir.clone();
    host::run(
        world,
        &[
            "verify",
            pack.to_str().unwrap(),
            "--from",
            from.to_str().unwrap(),
        ],
    )
    .await;
    let _ = fs::remove_dir_all(&from);
}

#[given(expr = "a docks session that has played {int} rounds")]
fn a_docks_session_that_has_played_n_rounds(world: &mut World, count: usize) {
    let pack = crate::support::copy_pack("docks", "played");
    let mut session = spookery_engine::testing::resume(&pack);
    for _ in 0..count {
        session
            .play(&spookery_engine::Presence::default())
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
        assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    }
}

#[when(expr = "two players play, a GM commits one round, and the players leave")]
async fn two_players_play_a_round(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, "rowan").await;
    host::claim_actor(world, &pack, "harbormouse").await;
    let _ = host::send_actor_line(world, "rowan", "wait", "\"kind\":").await;
    let _ = host::send_actor_line(world, "harbormouse", "wait", "\"kind\":").await;
    host::claim_gm(world).await;
    let _ = host::send_actor_line(world, "rowan", "wait", "\"kind\":").await;
    let _ = host::send_gm_tool_call(world, 7, "commit", r#"{"include_round":true}"#).await;
    host::release_actor(world, "harbormouse").await;
    host::wait_players(world, 1).await;
    host::release_actor(world, "rowan").await;
    host::wait_players(world, 0).await;
    host::stop(world);
}

#[when(expr = "the host of a claimed PC is killed and restarted")]
async fn the_host_of_a_claimed_pc_is_killed_and_restarted(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, "rowan").await;
    host::wait_players(world, 1).await;
    host::find_live_mut(world).process.take();
    host::stop(world);
    host::listen(world, &pack).await;
    host::wait_players(world, 0).await;
    host::stop(world);
}

#[when(expr = "a row in round 1's line is changed")]
fn a_row_in_round_1s_line_is_changed(world: &mut World) {
    let mut expected_stderr = String::new();
    edit_round_1_line(world, |text, line| {
        let world_time = text["rows"]["world_time"]
            .as_u64()
            .unwrap_or_else(|| panic!("{text}"));
        text["rows"]["world_time"] = Value::from(world_time + 1);
        let rev = line.state_rev_after();
        expected_stderr = format!("state_rev {rev} round 1: state_hash differed");
    });
    world.expected_stderr = expected_stderr;
}

#[when(expr = "the pack bytes are remembered")]
fn the_pack_bytes_are_remembered(world: &mut World) {
    world.pack_files_before = host::read_files(host::find_pack(world));
}

#[then(expr = "stdout says the save was replayed")]
fn stdout_names_the_rebuilt_save(world: &mut World) {
    let rev = replay_world(host::find_pack(world)).state_rev;
    assert!(
        world.stdout.contains("replayed ") && world.stdout.contains("lines, state_rev "),
        "{}",
        world.stdout
    );
    assert!(
        world.stdout.contains(&format!("state_rev {rev}")),
        "stdout {} live {rev}",
        world.stdout
    );
}

#[then(regex = r"^stderr names (?:that line|that bundle|the missing line|the next checkpoint)$")]
fn stderr_names_the_edited_part(world: &mut World) {
    assert!(
        world.stderr.contains(world.expected_stderr.trim()),
        "missing {}\n{}",
        world.expected_stderr,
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
    world.expected_stderr = "surplus".to_string();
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
        world.stderr.contains(&world.expected_stderr),
        "missing {}\n{}",
        world.expected_stderr,
        world.stderr
    );
    assert!(world.stderr.contains("bundle-"), "{}", world.stderr);
}

/// Edit the stored journal line that holds round 1, and keep each line's state checksum. `edit`
/// gets the line as JSON and the line it reads back as.
pub(super) fn edit_round_1_line(
    world: &mut World,
    edit: impl FnOnce(&mut Value, &spookery_engine::testing::journal::Line),
) {
    use spookery_engine::testing::journal;
    let pack = host::find_pack(world);
    let path =
        journal::find_bundle(pack, "round-0001").unwrap_or_else(|err| panic!("{}", err.detail));
    let journal_lines = journal::read_lines(pack).unwrap_or_else(|err| panic!("{}", err.detail));
    let round_1_line = journal_lines
        .iter()
        .find(|line| matches!(line, journal::Line::Change(change) if change.rounds.first().is_some_and(|round| round.round_index == 1)))
        .unwrap_or_else(|| panic!("no line holds round 1"));
    let mut edit = Some(edit);
    journal::edit_open_text(&path, |text| {
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        let at = lines
            .iter()
            .position(|stored| stored.contains("\"start\""))
            .unwrap_or_else(|| panic!("no first line\n{text}"));
        let mut line: Value = serde_json::from_str(&lines[at]).unwrap();
        (edit.take().unwrap())(&mut line, round_1_line);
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
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend(br#"{"torn":"#);
    fs::write(&path, bytes).unwrap();
}

#[when(expr = "the session is opened again")]
fn the_session_is_opened_again(world: &mut World) {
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

#[when(expr = "one line in a closed bundle is changed")]
fn one_line_in_a_closed_bundle_is_changed(world: &mut World) {
    let pack = host::find_pack(world);
    let bundles = spookery_engine::testing::journal::list_bundles(pack)
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let (bundle, bundle_path) = bundles
        .into_iter()
        .find(|(bundle, _)| bundle.ends_with(".gz"))
        .unwrap_or_else(|| panic!("no closed bundle"));
    let uncompressed = gunzip_file(&bundle_path);
    let text = String::from_utf8(uncompressed).unwrap_or_else(|err| panic!("{err}"));
    let line = name_changed_line(&bundle, &bundle_path, &text);
    let next = spookery_engine::testing::journal::gzip_bytes(&change_payload(&text))
        .unwrap_or_else(|err| panic!("gzip: {err}"));
    fs::write(&bundle_path, next).unwrap();
    world.expected_stderr = format!("{line}: row world_time differed");
}

#[when(expr = "one line in the open bundle is changed")]
fn one_line_in_the_open_bundle_is_changed(world: &mut World) {
    let pack = host::find_pack(world);
    let bundle_path = spookery_engine::testing::journal::find_open_bundle(pack)
        .unwrap_or_else(|| panic!("no open bundle"));
    let bundle = bundle_path
        .file_name()
        .and_then(|file| file.to_str())
        .unwrap_or("bundle")
        .to_string();
    let mut line = String::new();
    spookery_engine::testing::journal::edit_open_text(&bundle_path, |text| {
        line = name_changed_line(&bundle, &bundle_path, &text);
        String::from_utf8(change_payload(&text)).unwrap()
    });
    world.expected_stderr = format!("{line}: state_hash differed");
}

/// The line of `bundle` at `bundle_path` that `change_payload` changes in its stored `text`, as
/// verify names it: `state_rev 1 round 1`.
fn name_changed_line(bundle: &str, bundle_path: &std::path::Path, text: &str) -> String {
    let lines = spookery_engine::testing::journal::read_bundle(bundle_path);
    let at = text
        .find("\"world_time\":")
        .map(|end| text[..end].matches('\n').count());
    let at = at.unwrap_or_else(|| panic!("no line holds world_time"));
    let spookery_engine::testing::journal::Line::Change(change) = &lines[at] else {
        panic!("{bundle} line {at} is not a change line");
    };
    let round = change.rounds.last().map(|round| round.round_index);
    let round = round.unwrap_or_else(|| panic!("{bundle} line {at} holds no round"));
    format!("state_rev {} round {round}", change.state_rev_after)
}

/// Change a row's value in the stored text, not the stored state checksum.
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

/// Replace the intents of the last round of the open bundle's last line with one `wait`, and keep
/// the line's state checksum. The rows stay as they were, so only the line's text differs.
#[when(expr = "the intents of the last line in the open bundle are changed")]
fn the_intents_of_the_last_open_line_are_changed(world: &mut World) {
    let bundle_path = spookery_engine::testing::journal::find_open_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no open bundle"));
    let lines = spookery_engine::testing::journal::read_bundle(&bundle_path);
    let Some(spookery_engine::testing::journal::Line::Change(change)) = lines.last() else {
        panic!("the last line is not a change line");
    };
    let round = change.rounds.last().unwrap_or_else(|| panic!("no round"));
    let (state_rev, round_index) = (change.state_rev_after, round.round_index);
    spookery_engine::testing::journal::edit_open_text(&bundle_path, |text| {
        let last = text
            .lines()
            .last()
            .unwrap_or_else(|| panic!("empty bundle"));
        let mut line: Value = serde_json::from_str(last).unwrap_or_else(|err| panic!("{err}"));
        let rounds = line["rounds"]
            .as_array_mut()
            .unwrap_or_else(|| panic!("{last}"));
        let intent = serde_json::json!({
            "id": "i1",
            "round_index": round_index,
            "actor": "rowan",
            "source": "player",
            "verb": "wait",
            "target": {},
            "args": {},
            "rationale_code": ""
        });
        (rounds.last_mut().unwrap())["intents"] = Value::from(vec![intent]);
        text.replacen(last, &line.to_string(), 1)
    });
    world.expected_stderr =
        format!("state_rev {state_rev} round {round_index}: state_hash differed");
}

/// Remove the open bundle's second line, so the line after it is checked against the state
/// checksum stored at that place.
#[when(expr = "the second line of the open bundle is removed")]
fn the_second_line_of_the_open_bundle_is_removed(world: &mut World) {
    edit_open_lines(world, |lines| {
        lines.remove(1);
    });
}

#[when(expr = "the last two lines of the open bundle are swapped")]
fn the_last_two_lines_of_the_open_bundle_are_swapped(world: &mut World) {
    edit_open_lines(world, |lines| {
        let len = lines.len();
        lines.swap(len - 2, len - 1);
    });
}

/// Edit the open bundle's three stored lines as `edit` says. The line now second reads as
/// `state_rev` 2 and round 2 and reaches a save no line was committed with.
fn edit_open_lines(world: &mut World, edit: impl FnOnce(&mut Vec<&str>)) {
    let bundle_path = spookery_engine::testing::journal::find_open_bundle(host::find_pack(world))
        .unwrap_or_else(|| panic!("no open bundle"));
    spookery_engine::testing::journal::edit_open_text(&bundle_path, |text| {
        let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
        assert_eq!(lines.len(), 3, "{text}");
        edit(&mut lines);
        lines.concat()
    });
    world.expected_stderr = "state_rev 2 round 2: state_hash differed".into();
}

#[when(regex = r"^the (first|middle) closed bundle is removed$")]
fn a_closed_bundle_is_removed(world: &mut World, position: String) {
    let at = if position == "first" { 0 } else { 1 };
    let (_, bundle_path) = list_closed_bundles(world).swap_remove(at);
    let lines = spookery_engine::testing::journal::read_bundle(&bundle_path);
    let first = lines.first().unwrap_or_else(|| panic!("an empty bundle"));
    world.expected_stderr = format!(
        "state_rev {} missing: no journal line",
        first.state_rev_after()
    );
    fs::remove_file(&bundle_path).unwrap();
}

/// Play the same world again in a fresh copy of the pack, where rowan travels to the street in
/// round 3, and put that copy's second closed bundle in place of the pack's.
#[when(expr = "the middle closed bundle is swapped for one from a copy where rowan travels")]
fn the_middle_closed_bundle_is_swapped(world: &mut World) {
    let pack = host::find_pack(world);
    let rounds = spookery_engine::testing::journal::list_round_keys(pack);
    assert_eq!(rounds.len(), 6, "the pack played 6 rounds: {rounds:?}");
    let copy = crate::support::copy_pack("docks", "other-copy");
    crate::support::set_pack_rounds(&copy, "checkpoint_every", 2);
    let mut session = spookery_engine::testing::resume(&copy);
    let nobody = spookery_engine::Presence::default();
    let rowan = spookery_engine::Presence {
        players: 1,
        actors_present: vec!["rowan".into()],
    };
    for round_index in 1..=6 {
        if round_index == 3 {
            let queued =
                session.queue_player_verb(&rowan, &"rowan".into(), "travel", Some("docks_street"));
            queued.unwrap_or_else(|refusal| panic!("{refusal:?}"));
        }
        let presence = if round_index == 3 { &rowan } else { &nobody };
        session
            .play(presence)
            .unwrap_or_else(|err| panic!("round: {err}"));
    }
    spookery_engine::startup::close(&mut session).unwrap_or_else(|err| panic!("close: {err}"));
    drop(session);
    let closed = list_closed_bundles(world);
    let (bundle, bundle_path) = &closed[1];
    let copy_bundle_path = copy.join("state/journal").join(bundle);
    fs::copy(&copy_bundle_path, bundle_path).unwrap_or_else(|err| panic!("copy {bundle}: {err}"));
    let _ = fs::remove_dir_all(&copy);
    let lines = spookery_engine::testing::journal::read_bundle(&closed[2].1);
    let next_checkpoint = lines.iter().find_map(|line| match line {
        spookery_engine::testing::journal::Line::Checkpoint(checkpoint) => Some(checkpoint),
        spookery_engine::testing::journal::Line::Change(_) => None,
    });
    let next_checkpoint =
        next_checkpoint.unwrap_or_else(|| panic!("{} has no checkpoint", closed[2].0));
    world.expected_stderr = format!(
        "state_rev {} checkpoint {}: state hash differed",
        next_checkpoint.state_rev, next_checkpoint.round_index
    );
}

/// The closed bundles of the pack, in order. There are three.
fn list_closed_bundles(world: &World) -> Vec<(String, std::path::PathBuf)> {
    let bundles = spookery_engine::testing::journal::list_bundles(host::find_pack(world))
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let closed: Vec<_> = bundles
        .into_iter()
        .filter(|(bundle, _)| bundle.ends_with(".gz"))
        .collect();
    assert_eq!(closed.len(), 3, "{closed:?}");
    closed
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

#[then(expr = "the session still opens")]
fn the_session_still_opens(world: &mut World) {
    resume_as_writer(host::find_pack(world));
}

#[when(expr = "save.yaml is removed")]
fn save_yaml_is_removed(world: &mut World) {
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
    make_unreadable(&world.pack_before_round_dir.join("state/save.yaml"));
}

#[when(expr = "the operator rebuilds the save")]
fn the_operator_rebuilds_the_save(world: &mut World) {
    resume_as_writer(host::find_pack(world));
}

#[then(expr = "the save hash matches the latest checkpoint")]
fn the_save_hash_matches_the_latest_checkpoint(world: &mut World) {
    let pack = host::find_pack(world);
    let lines = spookery_engine::testing::journal::read_lines(pack)
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let checkpoint = spookery_engine::testing::journal::find_latest_checkpoint(&lines)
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
    world.save_before = fs::read_to_string(save).unwrap_or_else(|err| panic!("read save: {err}"));
}

/// Leave the journal as a commit whose `save.yaml` and checkpoint file did not land.
#[when(expr = "save.yaml and the checkpoint file are rolled back")]
fn save_and_checkpoint_file_are_rolled_back(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let lines = spookery_engine::testing::journal::read_lines(&pack)
        .unwrap_or_else(|err| panic!("{}", err.detail));
    let checkpoint = spookery_engine::testing::journal::find_latest_checkpoint(&lines)
        .unwrap_or_else(|| panic!("no checkpoint"));
    let checkpoint_path = pack
        .join("state/checkpoints")
        .join(format!("{}.yaml", checkpoint.state_rev));
    fs::remove_file(checkpoint_path).unwrap_or_else(|err| panic!("remove checkpoint file: {err}"));
    fs::write(pack.join("state/save.yaml"), &world.save_before).unwrap();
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

#[when(expr = "the first closed checkpoint file is changed")]
fn the_first_closed_checkpoint_file_is_changed(world: &mut World) {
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
        .unwrap_or_else(|| panic!("no checkpoint file"));
    let path = dir.join(format!("{first}.yaml"));
    let mut text = fs::read(&path).unwrap();
    text.extend_from_slice(b"# changed\n");
    fs::write(&path, text).unwrap();
    world.expected_stderr = "bundle-0000.jsonl.gz: state hash differed".into();
}

#[when(expr = "what round {int} showed is changed in its line")]
fn what_round_n_showed_is_changed(world: &mut World, round_index: u64) {
    spookery_engine::testing::journal::change_what_round_showed(
        host::find_pack(world),
        round_index,
    );
}
