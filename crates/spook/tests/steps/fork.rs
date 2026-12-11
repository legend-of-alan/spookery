//! Steps for `spook fork`: a new pack holding the world as it stood after a round.

use std::fs;
use std::path::{Path, PathBuf};

use cucumber::{then, when};
use spookery_engine::testing::replay_world;

use crate::support;
use crate::World;

use super::host;
use super::migrate::append_newline;
use super::wake;

#[when(expr = "the world after round {int} is remembered")]
fn the_world_after_round_n_is_remembered(world: &mut World, round_index: u64) {
    let save = replay_world(host::find_pack(world));
    assert_eq!(save.round_index, round_index);
    let save_text = spookery_engine::emit_save(&save).unwrap();
    world.remembered_save_texts.push((round_index, save_text));
}

#[when(expr = "the operator forks the pack at round {int}")]
async fn the_operator_takes_the_world_at_round(world: &mut World, round_index: u64) {
    let pack = host::find_pack(world).to_path_buf();
    let fork_dir = support::build_fresh_path("fork");
    run_spook_at_round(world, &pack, round_index, &fork_dir).await;
}

#[when(regex = r"^the operator forks the pack at round (\d+) into (.+)$")]
async fn the_operator_takes_the_world_at_round_into(
    world: &mut World,
    round_index: u64,
    target: String,
) {
    let pack = host::find_pack(world).to_path_buf();
    let fork_dir = match target.as_str() {
        "a non-empty directory" => {
            let dir = support::create_fresh_dir("fork-full");
            fs::write(dir.join("keep.txt"), b"keep\n").unwrap();
            dir
        }
        "a file" => {
            let file_path = support::build_fresh_path("fork-file");
            fs::write(&file_path, b"keep\n").unwrap();
            file_path
        }
        "a directory with no parent" => support::build_fresh_path("fork-orphan").join("fork"),
        "the pack's rules/fork" => pack.join("rules/fork"),
        "the pack's rules/fork/inner" => {
            fs::create_dir(pack.join("rules/fork")).unwrap();
            pack.join("rules/fork/inner")
        }
        _ => panic!("unknown fork target {target}"),
    };
    world.fork_dir_contents_before = read_contents(&fork_dir);
    run_spook_at_round(world, &pack, round_index, &fork_dir).await;
}

#[when(expr = "the pack is moved aside and forked back to its path at round {int}")]
async fn the_pack_is_moved_aside_and_taken_back_at_round(world: &mut World, round_index: u64) {
    let pack = host::find_pack(world).to_path_buf();
    let mut moved_name = pack.file_name().unwrap().to_os_string();
    moved_name.push("-old");
    let moved_pack_dir = pack.with_file_name(moved_name);
    fs::rename(&pack, &moved_pack_dir).unwrap();
    world.moved_pack_dir = moved_pack_dir.clone();
    run_spook_at_round(world, &moved_pack_dir, round_index, &pack).await;
}

#[then(expr = "stdout names the fork at round {int} and its next steps")]
fn stdout_names_the_round_and_next_steps(world: &mut World, round_index: u64) {
    let fork_dir = world.fork_dir.display();
    let expected = format!(
        "forked world at round {round_index} into {fork_dir}\n\
         edit the rules, run spook migrate in {fork_dir}, then spook run {fork_dir}\n"
    );
    assert_eq!(world.stdout, expected);
}

#[then(expr = "the fork holds the pack files and one save")]
fn the_new_pack_holds_the_pack_files_and_one_save(world: &mut World) {
    let pack = host::find_pack(world);
    let mut pack_files: Vec<(String, Vec<u8>)> = host::read_relative_files(pack)
        .into_iter()
        .filter(|(file, _)| !file.starts_with("state/"))
        .collect();
    let mut fork_files = host::read_relative_files(&world.fork_dir);
    let save_index = fork_files
        .iter()
        .position(|(file, _)| file == "state/save.yaml")
        .unwrap_or_else(|| panic!("the fork has no save: {fork_files:?}"));
    fork_files.remove(save_index);
    pack_files.sort();
    fork_files.sort();
    assert_eq!(fork_files, pack_files);
}

#[then(expr = "the fork is the world after round {int}, stamped when it forked")]
fn the_new_pack_is_the_world_stamped_when_written(world: &mut World, round_index: u64) {
    let fork = replay_world(&world.fork_dir);
    let last_round_at = chrono::DateTime::parse_from_rfc3339(&fork.last_round_at)
        .unwrap_or_else(|err| panic!("{err}: {}", fork.last_round_at));
    let last_round_at_unix_secs = u64::try_from(last_round_at.timestamp()).unwrap();
    let (start_unix_secs, end_unix_secs) = world.fork_run_unix_secs;
    assert!(
        (start_unix_secs..=end_unix_secs).contains(&last_round_at_unix_secs),
        "{} is outside the fork's run",
        fork.last_round_at
    );
    expect_world_but_last_round_at(world, round_index);
}

#[then(expr = "the fork is the world after round {int} but for its stamp")]
fn the_new_pack_is_the_world_but_for_its_stamp(world: &mut World, round_index: u64) {
    expect_world_but_last_round_at(world, round_index);
}

#[when(expr = "the operator plays a round on the fork")]
async fn the_operator_plays_a_round_on_the_new_pack(world: &mut World) {
    let fork_dir = world.fork_dir.clone();
    host::run(world, &["round", fork_dir.to_str().unwrap()]).await;
}

#[when(expr = "a rule file of the fork gains a byte")]
fn a_rule_file_of_the_new_pack_gains_a_byte(world: &mut World) {
    append_newline(&world.fork_dir.join("rules/verbs.yaml"));
}

#[when(expr = "the operator migrates the fork")]
async fn the_operator_migrates_the_new_pack(world: &mut World) {
    let fork_dir = world.fork_dir.clone();
    host::run(world, &["migrate", fork_dir.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
}

#[then(expr = "spook verify passes on the fork")]
async fn spook_verify_passes_on_the_new_pack(world: &mut World) {
    let fork_dir = world.fork_dir.clone();
    host::run(world, &["verify", fork_dir.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
}

#[then(expr = "the fork is at round {int}")]
fn the_new_pack_is_at_round(world: &mut World, round_index: u64) {
    assert_eq!(replay_world(&world.fork_dir).round_index, round_index);
}

#[then(expr = "the pack is at round {int}")]
fn the_pack_is_at_round(world: &mut World, round_index: u64) {
    assert_eq!(
        replay_world(host::find_pack(world)).round_index,
        round_index
    );
}

#[when(expr = "the fork is served in this process")]
async fn the_new_pack_is_served_in_this_process(world: &mut World) {
    let fork_dir = world.fork_dir.clone();
    host::serve_in_process(world, &fork_dir).await;
}

#[when(expr = "the wake timer passes one interval with nobody in the session")]
async fn the_wake_timer_passes_one_interval(world: &mut World) {
    host::release_probe_gm(world).await;
    wake::advance_and_read_status(world, wake::INTERVAL).await;
    host::release_probe_gm(world).await;
}

#[when(expr = "spook run serves the pack")]
async fn spook_run_serves_the_pack(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
}

#[when(expr = "rowan claims, waits and the round commits")]
async fn rowan_claims_waits_and_the_round_commits(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::claim_rowan(world, &pack).await;
    wake::commit_rowan_wait(world, &pack).await;
}

#[when(expr = "rowan waits and the round commits")]
async fn rowan_waits_and_the_round_commits(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    wake::commit_rowan_wait(world, &pack).await;
}

#[then(expr = "the moved-aside pack still opens at round {int}")]
fn the_moved_aside_pack_still_opens_at_round(world: &mut World, round_index: u64) {
    let session = support::resume(&world.moved_pack_dir);
    assert_eq!(session.world().round_index, round_index);
}

#[when(expr = "the pack file {word} no longer loads")]
fn the_pack_file_no_longer_loads(world: &mut World, file: String) {
    fs::write(host::find_pack(world).join(file), "rules: [not closed\n").unwrap();
}

#[then(expr = "no fork was written")]
fn nothing_was_written(world: &mut World) {
    assert!(!world.fork_dir.exists(), "{}", world.fork_dir.display());
}

#[when(expr = "a crashed trim left the checkpoint at round {int} as the base")]
fn a_crashed_trim_left_the_checkpoint_as_the_base(world: &mut World, round_index: u64) {
    let state_dir = host::find_pack(world).join("state");
    let checkpoint_text = fs::read_dir(state_dir.join("checkpoints"))
        .unwrap()
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .find(|text| spookery_engine::parse_save(text).unwrap().round_index == round_index)
        .unwrap_or_else(|| panic!("no checkpoint at round {round_index}"));
    fs::write(state_dir.join("journal/base.yaml"), checkpoint_text).unwrap();
}

#[then(expr = "the fork's directory is as it was")]
fn the_target_directory_is_as_it_was(world: &mut World) {
    assert_eq!(
        read_contents(&world.fork_dir),
        world.fork_dir_contents_before
    );
}

/// Runs `spook fork` from `pack` at `round_index` into `new_pack_dir`, keeping the clock's Unix
/// seconds when it started and ended.
async fn run_spook_at_round(world: &mut World, pack: &Path, round_index: u64, new_pack_dir: &Path) {
    world.fork_dir = new_pack_dir.to_path_buf();
    let start_unix_secs = spookery_host::read_clock_unix_secs();
    let round_text = round_index.to_string();
    let args = [
        "fork",
        pack.to_str().unwrap(),
        &round_text,
        new_pack_dir.to_str().unwrap(),
    ];
    host::run(world, &args).await;
    world.fork_run_unix_secs = (start_unix_secs, spookery_host::read_clock_unix_secs());
}

/// The fork's world and the remembered world after `round_index` are one save, `last_round_at`
/// left out.
fn expect_world_but_last_round_at(world: &World, round_index: u64) {
    let (_, remembered_text) = world
        .remembered_save_texts
        .iter()
        .find(|(remembered_round_index, _)| *remembered_round_index == round_index)
        .unwrap_or_else(|| panic!("no world remembered after round {round_index}"));
    let fork_text = spookery_engine::emit_save(&replay_world(&world.fork_dir)).unwrap();
    assert_eq!(
        remove_last_round_at_line(&fork_text),
        remove_last_round_at_line(remembered_text)
    );
}

fn remove_last_round_at_line(save_text: &str) -> String {
    save_text
        .lines()
        .filter(|line| !line.starts_with("last_round_at:"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What is at `dir_or_file`: nothing, a file's bytes, or every file under a directory.
fn read_contents(dir_or_file: &Path) -> Option<Vec<(PathBuf, Vec<u8>)>> {
    if dir_or_file.is_dir() {
        return Some(host::read_files(dir_or_file));
    }
    fs::read(dir_or_file)
        .ok()
        .map(|bytes| vec![(dir_or_file.to_path_buf(), bytes)])
}
