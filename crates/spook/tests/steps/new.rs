use spookery_engine::testing::{read_position_text, replay_world};
use spookery_engine::{component, entity};
use std::fs;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when};

use crate::support;
use crate::World;

use super::host;
use super::pack_copy::read_flags;
use super::process::{spawn_play, wait_play};

const TEMPLATE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/templates/starter");

#[when(expr = "the operator runs spook new in a fresh directory")]
async fn the_operator_makes_a_pack_in_a_fresh_directory(world: &mut World) {
    let pack = build_fresh_path("pack");
    create_pack(world, &pack).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    world.pack = Some(pack);
}

#[then(expr = "stdout names the next commands")]
fn stdout_names_the_next_commands(world: &mut World) {
    let pack = host::find_pack(world);
    let text = pack.to_str().unwrap();
    for line in [
        format!("Wrote {text}"),
        format!("spook check {text}"),
        format!("spook run {text}"),
        "spook play\n".to_string(),
    ] {
        assert!(
            world.stdout.contains(&line),
            "missing {line}\n{}",
            world.stdout
        );
    }
}

#[then(expr = "the written files match the starter template")]
fn the_written_files_match_the_starter_template(world: &mut World) {
    let pack = host::find_pack(world);
    assert_eq!(
        read_relative_files(pack),
        read_relative_files(Path::new(TEMPLATE_DIR))
    );
}

#[given(expr = "a non-empty directory")]
fn a_non_empty_directory(world: &mut World) {
    let dir = build_fresh_path("full");
    fs::create_dir(&dir).unwrap_or_else(|err| panic!("mkdir: {err}"));
    fs::write(dir.join("keep.txt"), b"keep\n").unwrap();
    world.pack = Some(dir);
    world.pack_files_before = host::read_files(host::find_pack(world));
}

#[when(expr = "the operator runs spook new on that directory")]
async fn the_operator_makes_a_pack_on_that_directory(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    create_pack(world, &pack).await;
}

#[when(expr = "the operator runs spook new under a missing parent")]
async fn the_operator_makes_a_pack_under_a_missing_parent(world: &mut World) {
    let parent = build_fresh_path("missing");
    let pack = parent.join("pack");
    create_pack(world, &pack).await;
    world.pack = Some(parent);
}

#[then(expr = "stderr names the missing parent")]
fn stderr_names_the_missing_parent(world: &mut World) {
    let parent = host::find_pack(world);
    let expected = format!("{} does not exist", parent.display());
    assert_eq!(world.stderr.trim(), expected, "{}", world.stderr);
}

#[then(expr = "the missing parent was not created")]
fn the_missing_parent_was_not_created(world: &mut World) {
    let parent = host::find_pack(world);
    assert!(!parent.exists(), "{}", parent.display());
}

#[when(expr = "the operator runs spook new beside a marker file")]
async fn the_operator_makes_a_pack_beside_a_marker_file(world: &mut World) {
    let parent = build_fresh_path("sandbox");
    fs::create_dir(&parent).unwrap_or_else(|err| panic!("mkdir: {err}"));
    fs::write(parent.join("keep.txt"), b"keep\n").unwrap();
    world.pack_files_before = host::read_files(Path::new(TEMPLATE_DIR));
    world.now_bytes = fs::read(parent.join("keep.txt")).unwrap();
    let pack = parent.join("pack");
    create_pack(world, &pack).await;
    world.pack = Some(parent);
}

#[then(expr = "the marker file is unchanged")]
fn the_marker_file_is_unchanged(world: &mut World) {
    let parent = host::find_pack(world);
    let bytes = fs::read(parent.join("keep.txt")).unwrap();
    assert_eq!(bytes, world.now_bytes);
}

#[then(expr = "the parent gained only the new pack")]
fn the_parent_gained_only_the_pack(world: &mut World) {
    let parent = host::find_pack(world);
    let mut files = fs::read_dir(parent)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    files.sort();
    assert_eq!(files, vec!["keep.txt".to_string(), "pack".to_string()]);
    let pack = parent.join("pack");
    assert_eq!(
        read_relative_files(&pack),
        read_relative_files(Path::new(TEMPLATE_DIR))
    );
}

#[then(expr = "the starter template is unchanged")]
fn the_starter_template_is_unchanged(world: &mut World) {
    assert_eq!(
        host::read_files(Path::new(TEMPLATE_DIR)),
        world.pack_files_before
    );
}

#[when(expr = "play joins that pack on a free loopback address")]
async fn play_joins_that_pack_on_a_free_loopback_address(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    let addr = host::read_game_addr(world);
    world.play = Some(spawn_play(&addr, "ada", &[]));
    wait_play(world, "You are in Yard.").await;
}

#[then(expr = "the travel committed a round")]
async fn the_travel_committed_a_round(world: &mut World) {
    wait_play(world, "You are in Lane.").await;
    let pack = host::find_pack(world);
    let now = replay_world(pack);
    assert_eq!(read_position_text(&now, "ada"), "lane");
    assert!(now.round_index >= 1, "no round");
}

#[when(expr = "the operator runs spook new beside that pack")]
async fn the_operator_makes_a_pack_beside_that_pack(world: &mut World) {
    let pack = host::find_pack(world);
    let dir = pack.file_name().unwrap().to_string_lossy();
    let untouched_pack_dir = pack.parent().unwrap().join(format!("{dir}-idle"));
    let _ = fs::remove_dir_all(&untouched_pack_dir);
    create_pack(world, &untouched_pack_dir).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    world.untouched_pack_dir = untouched_pack_dir;
}

#[when(expr = "the operator plays a round on that untouched pack")]
async fn the_operator_plays_a_round_on_that_untouched_pack(world: &mut World) {
    let untouched_pack_dir = world.untouched_pack_dir.clone();
    host::run(world, &["round", untouched_pack_dir.to_str().unwrap()]).await;
}

#[then(expr = "the keeper habit has set tended")]
fn the_keeper_habit_has_set_tended(world: &mut World) {
    let untouched_pack_dir = world.untouched_pack_dir.clone();
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    let now = replay_world(&untouched_pack_dir);
    assert_eq!(now.world_time, 60, "idle round did not advance 60 ticks");
    let keeper = entity::Id::Actor("keeper".into());
    let control_type = now.reader().get::<component::ControlType>(&keeper).get();
    let npc = Some(component::ControlType::Npc);
    assert_eq!(control_type, npc, "keeper missing: {control_type:?}");
    let flags = read_flags(&now, "keeper");
    assert!(flags.iter().any(|flag| flag == "tended"), "{flags:?}");
    let _ = fs::remove_dir_all(untouched_pack_dir);
}

#[when(
    expr = "the keeper's cast file puts the keeper in the yard before round 1, and the operator runs migrate"
)]
async fn the_keepers_cast_file_puts_the_keeper_in_the_yard(world: &mut World) {
    let untouched_pack_dir = world.untouched_pack_dir.clone();
    super::pack_copy::replace_in_file(
        &untouched_pack_dir.join("cast/keeper.md"),
        "place: lane\n",
        "place: yard\n",
    );
    host::run(world, &["migrate", untouched_pack_dir.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
}

#[then(expr = "the keeper is in the yard and that pack verifies")]
async fn the_keeper_is_in_the_yard(world: &mut World) {
    let untouched_pack_dir = world.untouched_pack_dir.clone();
    host::run(world, &["verify", untouched_pack_dir.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    assert_eq!(
        read_position_text(&replay_world(&untouched_pack_dir), "keeper"),
        "yard"
    );
    let _ = fs::remove_dir_all(untouched_pack_dir);
}

async fn create_pack(world: &mut World, pack: &Path) {
    host::run(world, &["new", pack.to_str().unwrap()]).await;
}

fn build_fresh_path(label: &str) -> PathBuf {
    let dir = support::create_fresh_dir(&format!("new-{label}"));
    fs::remove_dir(&dir).unwrap();
    dir
}

fn read_relative_files(root: &Path) -> Vec<(String, Vec<u8>)> {
    host::read_files(root)
        .into_iter()
        .map(|(path, bytes)| {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            (rel, bytes)
        })
        .collect()
}
