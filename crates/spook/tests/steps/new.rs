use spookery_engine::testing::{read_position_text, replay_world};
use spookery_engine::{component, entity};
use std::fs;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when};

use crate::support;
use crate::World;

use super::common::{read_flags, spawn_play, wait_play};
use super::host;

const TEMPLATE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/templates/starter");

#[when(expr = "the operator runs spook new in a fresh directory")]
async fn the_operator_runs_spook_new_in_a_fresh_directory(world: &mut World) {
    let pack = build_fresh_path("pack");
    create_pack(world, &pack).await;
    assert_eq!(world.code, Some(0), "{}", world.stderr);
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
    world.before = host::read_files(host::find_pack(world));
}

#[when(expr = "the operator runs spook new on that directory")]
async fn the_operator_runs_spook_new_on_that_directory(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    create_pack(world, &pack).await;
}

#[when(expr = "the operator runs spook new under a missing parent")]
async fn the_operator_runs_spook_new_under_a_missing_parent(world: &mut World) {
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
async fn the_operator_runs_spook_new_beside_a_marker_file(world: &mut World) {
    let parent = build_fresh_path("sandbox");
    fs::create_dir(&parent).unwrap_or_else(|err| panic!("mkdir: {err}"));
    fs::write(parent.join("keep.txt"), b"keep\n").unwrap();
    world.before = host::read_files(Path::new(TEMPLATE_DIR));
    world.now_bytes = fs::read(parent.join("keep.txt")).unwrap();
    let pack = parent.join("pack");
    create_pack(world, &pack).await;
    world.scratch = pack.to_str().unwrap().to_string();
    world.pack = Some(parent);
}

#[then(expr = "the marker file is unchanged")]
fn the_marker_file_is_unchanged(world: &mut World) {
    let parent = host::find_pack(world);
    let bytes = fs::read(parent.join("keep.txt")).unwrap();
    assert_eq!(bytes, world.now_bytes);
}

#[then(expr = "the parent gained only the new pack")]
fn the_parent_gained_only_the_new_pack(world: &mut World) {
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
    assert_eq!(host::read_files(Path::new(TEMPLATE_DIR)), world.before);
}

#[when(expr = "the operator runs spook check --json on the starter template")]
async fn the_operator_runs_spook_check_json_on_the_starter_template(world: &mut World) {
    host::run(world, &["check", "--json", TEMPLATE_DIR]).await;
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
async fn the_operator_runs_spook_new_beside_that_pack(world: &mut World) {
    let pack = host::find_pack(world);
    let dir = pack.file_name().unwrap().to_string_lossy();
    let idle = pack.parent().unwrap().join(format!("{dir}-idle"));
    let _ = fs::remove_dir_all(&idle);
    create_pack(world, &idle).await;
    assert_eq!(world.code, Some(0), "{}", world.stderr);
    world.scratch = idle.to_str().unwrap().to_string();
}

#[when(expr = "the operator plays a round on that untouched pack")]
async fn the_operator_plays_a_round_on_that_untouched_pack(world: &mut World) {
    let idle = PathBuf::from(&world.scratch);
    host::run(world, &["round", idle.to_str().unwrap()]).await;
}

#[then(expr = "the keeper habit has set tended")]
fn the_keeper_habit_has_set_tended(world: &mut World) {
    let idle = PathBuf::from(&world.scratch);
    assert_eq!(world.code, Some(0), "{}", world.stderr);
    let now = replay_world(&idle);
    assert_eq!(now.world_time, 60, "idle round did not advance 60 ticks");
    let keeper = entity::Id::Actor("keeper".into());
    let control_type = now.reader().get::<component::ControlType>(&keeper).get();
    let npc = Some(component::ControlType::Npc);
    assert_eq!(control_type, npc, "keeper missing: {control_type:?}");
    let flags = read_flags(&now, "keeper");
    assert!(flags.iter().any(|flag| flag == "tended"), "{flags:?}");
    let _ = fs::remove_dir_all(idle);
}

#[when(
    expr = "the keeper's cast file puts the keeper in the yard before round 1, and the operator runs migrate"
)]
async fn the_keepers_cast_file_puts_the_keeper_in_the_yard(world: &mut World) {
    let idle = PathBuf::from(&world.scratch);
    super::common::replace_in_file(
        &idle.join("cast/keeper.md"),
        "place: lane\n",
        "place: yard\n",
    );
    host::run(world, &["migrate", idle.to_str().unwrap()]).await;
    assert_eq!(world.code, Some(0), "{}", world.stderr);
}

#[then(expr = "the keeper is in the yard and that pack verifies")]
async fn the_keeper_is_in_the_yard(world: &mut World) {
    let idle = PathBuf::from(&world.scratch);
    host::run(world, &["verify", idle.to_str().unwrap()]).await;
    assert_eq!(world.code, Some(0), "{}", world.stderr);
    assert_eq!(read_position_text(&replay_world(&idle), "keeper"), "yard");
    let _ = fs::remove_dir_all(idle);
}

#[when(regex = r"^the operator migrates a copy of (\S+)$")]
async fn the_operator_migrates_a_copy(world: &mut World, pack: String) {
    let copy = support::create_fresh_dir("shipped-save");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    support::copy_dir(&root.join(pack), &copy);
    world.now_bytes = fs::read(copy.join("state/save.yaml")).unwrap();
    host::run(world, &["migrate", copy.to_str().unwrap()]).await;
    assert_eq!(world.code, Some(0), "{}", world.stderr);
    world.pack = Some(copy);
}

#[then(expr = "the copy's save changes only its seed and state_rev")]
fn the_copys_save_changes_only_its_header(world: &mut World) {
    let migrated = fs::read_to_string(host::find_pack(world).join("state/save.yaml")).unwrap();
    let shipped = String::from_utf8(world.now_bytes.clone()).unwrap();
    let is_kept = |line: &&str| !line.starts_with("seed:") && !line.starts_with("state_rev:");
    let migrated: Vec<&str> = migrated.lines().filter(is_kept).collect();
    let shipped: Vec<&str> = shipped.lines().filter(is_kept).collect();
    assert_eq!(migrated, shipped);
}

#[when(expr = "the first-pack guide steps are applied in order")]
async fn the_first_pack_guide_steps_are_applied_in_order(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let edits = read_guide_edits();
    assert!(edits.len() >= 4, "the guide has {} steps", edits.len());
    assert!(edits.iter().any(|edit| edit.mode == "create"));
    assert!(edits.iter().any(|edit| edit.mode == "append"));
    assert!(edits.iter().any(|edit| edit.mode == "insert-before"));
    for edit in &edits {
        apply_edit(&pack, edit);
    }
    let arg = support::build_pack_arg(&pack);
    host::run(world, &["check", "--json", &arg]).await;
    assert_eq!(world.code, Some(1), "{}", world.stdout);
    assert!(
        world.stdout.contains("PACK_REV_MISMATCH"),
        "{}",
        world.stdout
    );
    host::run(world, &["migrate", &arg]).await;
    assert_eq!(world.code, Some(0), "{}", world.stderr);
    host::run(world, &["check", "--json", &arg]).await;
}

struct Edit {
    path: String,
    mode: String,
    anchor: Option<String>,
    body: String,
}

fn read_guide_edits() -> Vec<Edit> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/first-pack.md");
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read guide: {err}"));
    let text = text.replace('\r', "");
    let mut edits = Vec::new();
    let mut rest = text.as_str();
    let opener = "```yaml path=";
    while let Some(start) = rest.find(opener) {
        let after = &rest[start + "```".len()..];
        let (info, tail) = after
            .split_once('\n')
            .unwrap_or_else(|| panic!("unclosed guide fence"));
        let end = tail
            .find("\n```")
            .unwrap_or_else(|| panic!("guide fence is not closed:\n{info}"));
        let body = tail[..end].to_string();
        edits.push(parse_edit(info, body));
        rest = &tail[end + "\n```".len()..];
    }
    assert!(!edits.is_empty(), "the guide has no applied steps");
    edits
}

fn parse_edit(info: &str, body: String) -> Edit {
    let info = info
        .strip_prefix("yaml ")
        .unwrap_or_else(|| panic!("{info}"));
    let (path, rest) = info
        .strip_prefix("path=")
        .and_then(|text| text.split_once(' '))
        .unwrap_or_else(|| panic!("guide fence needs a path: {info}"));
    let (mode, anchor) = if let Some(rest) = rest.strip_prefix("mode=") {
        if let Some((mode, anchor)) = rest.split_once(" anchor=") {
            (mode.to_string(), Some(anchor.to_string()))
        } else {
            (rest.to_string(), None)
        }
    } else {
        panic!("guide fence needs a mode: {info}");
    };
    assert!(
        !path.is_empty() && !path.starts_with('/') && !path.contains("..") && !path.contains(':'),
        "guide path escapes the pack: {path}"
    );
    Edit {
        path: path.to_string(),
        mode,
        anchor,
        body,
    }
}

fn apply_edit(pack: &Path, edit: &Edit) {
    let path = pack.join(&edit.path);
    let mut body = edit.body.replace('\r', "");
    if !body.ends_with('\n') {
        body.push('\n');
    }
    match edit.mode.as_str() {
        "create" => {
            assert!(!path.exists(), "{} already exists", edit.path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, body).unwrap();
        }
        "append" => {
            let mut text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("{err}"));
            if !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&body);
            fs::write(path, text).unwrap();
        }
        "insert-before" => {
            let anchor = edit
                .anchor
                .as_deref()
                .unwrap_or_else(|| panic!("no anchor"));
            let text = fs::read_to_string(&path).unwrap();
            fs::write(path, insert_before(&text, anchor, &body)).unwrap();
        }
        other => panic!("unknown guide mode {other}"),
    }
}

fn insert_before(text: &str, anchor: &str, body: &str) -> String {
    let mut out = String::new();
    let mut found = false;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        if !found && bare == anchor {
            found = true;
            out.push_str(body);
            if !body.ends_with('\n') {
                out.push('\n');
            }
        }
        out.push_str(line);
    }
    assert!(found, "anchor not in the file: {anchor:?}");
    out
}

async fn create_pack(world: &mut World, pack: &Path) {
    host::run(world, &["new", pack.to_str().unwrap()]).await;
}

fn build_fresh_path(label: &str) -> PathBuf {
    let dir = crate::support::create_fresh_dir(&format!("new-{label}"));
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
