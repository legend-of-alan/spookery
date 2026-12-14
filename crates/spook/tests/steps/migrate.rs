use spookery_engine::testing::{journal, read_position_text, replay_world};
use spookery_engine::{component, entity, Modifier, Presence};
use std::fs;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when};

use crate::support;
use crate::World;

use super::host;
use super::pack_copy::replace_in_file;

fn read_state_files(pack: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let state = pack.join("state");
    if state.is_dir() {
        host::read_files(&state)
    } else {
        Vec::new()
    }
}

fn read_docks_pack_rev() -> String {
    let root = spookery_engine::testing::build_pack_dir("docks");
    spookery_engine::loader::hash(&root).unwrap()
}

#[when(expr = "a pack file gains a byte")]
fn a_pack_file_gains_a_byte(world: &mut World) {
    the_pack_file_gains_a_byte(world, "cast/mira.md".to_string());
}

#[when(expr = "the pack file {word} gains a byte")]
fn the_pack_file_gains_a_byte(world: &mut World, file: String) {
    let pack = host::find_pack(world);
    append_newline(&pack.join(file));
    world.now_bytes = fs::read(pack.join("state/save.yaml")).unwrap();
}

/// Appends one newline to the file at `file_path`.
pub(crate) fn append_newline(file_path: &std::path::Path) {
    let mut body = fs::read_to_string(file_path).unwrap();
    body.push('\n');
    fs::write(file_path, body).unwrap();
}

#[given(expr = "one round has committed")]
#[when(expr = "one round has committed")]
async fn one_round_has_committed(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["round", pack.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    assert!(
        !spookery_engine::testing::journal::list_round_keys(&pack).is_empty(),
        "no round committed"
    );
}

#[when(expr = "the operator tries a round")]
async fn the_operator_tries_a_round(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    world.state_files = read_state_files(&pack);
    host::run(world, &["round", pack.to_str().unwrap()]).await;
}

#[when(expr = "the operator runs migrate")]
async fn the_operator_runs_the_command(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["migrate", pack.to_str().unwrap()]).await;
}

#[when(expr = "the operator migrates twice")]
async fn the_operator_migrates_twice(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let arg = pack.to_str().unwrap();
    for _ in 0..2 {
        host::run(world, &["migrate", arg]).await;
        assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
        assert!(world.stdout.is_empty(), "{}", world.stdout);
        assert!(world.stderr.is_empty(), "{}", world.stderr);
    }
}

#[when(expr = "the save is hand edited and a pack file gains a byte")]
fn the_save_is_hand_edited(world: &mut World) {
    let pack = host::find_pack(world);
    let now_path = pack.join("state/save.yaml");
    let mut text = fs::read_to_string(&now_path).unwrap();
    text = text.replace("world_time: 1080", "world_time: 7");
    text = text.replace("  rowan: docks_shop\n", "  rowan: mira_rooms\n");
    fs::write(&now_path, text).unwrap();
    a_pack_file_gains_a_byte(world);
}

#[when(expr = "the pack adds meter {string} with base {int}")]
fn the_pack_adds_meter(world: &mut World, id: String, base: i64) {
    let path = host::find_pack(world).join("rules/meters.yaml");
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str(&format!(
        "  - id: {id}\n    min: 0\n    base_cap: 10\n    max: 10\n    base: {base}\n"
    ));
    fs::write(&path, text).unwrap();
}

#[then(expr = "every actor reads {string} at {int} with a row at {int}")]
fn every_actor_reads_meter_at(world: &mut World, id: String, value: i64, base: i64) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    for (actor_id, _) in now.reader().query::<&component::ControlType>().iter() {
        let value_now = support::read_meter_value(&defs, &now, actor_id, &id);
        assert_eq!(value_now, Ok(value), "{actor_id} {id}");
        let row = now.reader().get::<component::Meter>(actor_id).get(&id);
        assert_eq!(row.map(|row| row.base), Some(base), "{actor_id} {id}");
    }
}

#[when(expr = "the save is replaced with a broken document")]
fn the_save_is_replaced(world: &mut World) {
    let pack = host::find_pack(world);
    fs::write(pack.join("state/save.yaml"), "schema: no\n").unwrap();
    world.pack_files_before = host::read_files(pack);
}

#[then(expr = "stderr names {word}")]
#[then(expr = "stderr names {string}")]
fn stderr_names(world: &mut World, text: String) {
    assert!(world.stderr.contains(&text), "{}", world.stderr);
}

#[then(expr = "the round writes nothing")]
fn the_round_writes_nothing(world: &mut World) {
    let pack = host::find_pack(world);
    assert_eq!(
        fs::read(pack.join("state/save.yaml")).unwrap(),
        world.now_bytes
    );
    assert_eq!(
        read_state_files(pack),
        world.state_files,
        "the round wrote under state/"
    );
}

#[then(expr = "spook check reports {word}")]
async fn spook_check_reports(world: &mut World, code: String) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["check", pack.to_str().unwrap()]).await;
    assert_eq!(
        world.exit_code,
        Some(1),
        "{}\n{}",
        world.stdout,
        world.stderr
    );
    assert!(world.stderr.contains(&code), "{}", world.stderr);
}

#[then(expr = "the host refuses to start with {word}")]
async fn the_host_refuses_to_start(world: &mut World, code: String) {
    let pack = host::find_pack(world).to_path_buf();
    let arg = support::build_pack_arg(&pack);
    let mut proc = support::spawn(&["run", &arg, "--addr", "127.0.0.1:0"]);
    let (status, _, stderr) = proc.wait_with_output().await;
    world.exit_code = status.code();
    world.stderr = stderr;
    assert_eq!(world.exit_code, Some(1), "{}", world.stderr);
    assert!(world.stderr.contains(&code), "{}", world.stderr);
}

#[then(expr = "state_rev is 2")]
fn state_rev_is_2(world: &mut World) {
    let now = replay_world(host::find_pack(world));
    assert_eq!(now.state_rev, 2);
    assert_eq!(now.pack_rev, read_docks_pack_rev());
    assert_eq!(read_position_text(&now, "rowan"), "docks_shop");
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Place("docks_shop".into()))
            .get("lamp_oil")
            .copied(),
        Some(4u32)
    );
    assert_eq!(now.last_round_at, "2026-01-01T00:00:00Z");
}

#[then(expr = "migrate keeps the header's hand edits and discards the others")]
fn keeps_the_headers_hand_edits(world: &mut World) {
    let pack = host::find_pack(world);
    let rev = spookery_engine::loader::hash(pack).unwrap();
    assert_ne!(rev, read_docks_pack_rev());
    let now = replay_world(pack);
    assert_eq!(now.pack_rev, rev);
    assert_eq!(now.state_rev, 1);
    assert_eq!(now.world_time, 7);
    assert_eq!(now.round_index, 0);
    assert_eq!(now.last_round_at, "2026-01-01T00:00:00Z");
    assert_eq!(read_position_text(&now, "rowan"), "docks_shop");
}

#[when(expr = "the shop's lamp oil is hand edited to {int}")]
fn the_shops_lamp_oil_is_hand_edited(world: &mut World, count: u32) {
    let pack = host::find_pack(world);
    let path = pack.join("state/save.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let edited = text.replacen("    lamp_oil: 4\n", &format!("    lamp_oil: {count}\n"), 1);
    assert_ne!(edited, text, "the shop did not hold 4 lamp oil\n{text}");
    fs::write(&path, edited).unwrap();
    world.pack_files_before = host::read_files(pack);
}

/// Puts the hand edit back over the checkpoint migrate restored, as a crash between migrate's
/// journal line and its save restore leaves the pack.
#[when(expr = "a crash left the hand edited save in place of the checkpoint")]
fn a_crash_left_the_hand_edited_save(world: &mut World) {
    let path = host::find_pack(world).join("state/save.yaml");
    let (_, edited) = (world.pack_files_before.iter())
        .find(|(file, _)| file.ends_with("state/save.yaml"))
        .unwrap_or_else(|| panic!("no hand edited save"));
    assert_ne!(
        &fs::read(&path).unwrap(),
        edited,
        "migrate did not restore the save"
    );
    fs::write(&path, edited).unwrap();
}

#[when(expr = "the journal is deleted")]
fn the_journal_is_deleted(world: &mut World) {
    let pack = host::find_pack(world);
    fs::remove_dir_all(pack.join("state/journal")).unwrap();
    world.now_bytes = fs::read(pack.join("state/save.yaml")).unwrap();
}

#[then(expr = "the save lists no meters on {word}")]
fn the_save_lists_no_meters_on(world: &mut World, entity_text: String) {
    let row = &support::read_save_json(host::find_pack(world))["meters"][&entity_text];
    assert!(row.is_null(), "{entity_text}: {row}");
}

#[then(expr = "the shop has {int} lamp oil")]
fn the_shop_has_lamp_oil(world: &mut World, count: u32) {
    let now = replay_world(host::find_pack(world));
    let shop = entity::Id::Place("docks_shop".into());
    let stock = now.reader().get::<component::Item>(&shop);
    assert_eq!(stock.get("lamp_oil").copied(), Some(count));
}

/// Reads the shop's lamp oil from the last change line of the journal.
#[then(expr = "the last change line records the shop's lamp oil at {int}")]
fn the_last_change_line_records_lamp_oil(world: &mut World, count: u32) {
    let lines =
        journal::read_lines(host::find_pack(world)).unwrap_or_else(|err| panic!("{}", err.detail));
    let change = (lines.iter().rev())
        .find_map(|line| match line {
            journal::Line::Change(change) => Some(change),
            journal::Line::Checkpoint(_) => None,
        })
        .expect("the journal has no change line");
    let shop = (change.diff.entries.get("items.place:docks_shop"))
        .unwrap_or_else(|| panic!("the line lists no shop item\n{change:?}"));
    assert_eq!(
        shop.get("lamp_oil"),
        Some(&serde_json::json!(count)),
        "{change:?}"
    );
}

#[when(regex = r"^the operator migrates a copy of (\S+)$")]
async fn the_operator_migrates_a_copy(world: &mut World, pack: String) {
    let copy = support::create_fresh_dir("shipped-save");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    support::copy_dir(&root.join(pack), &copy);
    world.now_bytes = fs::read(copy.join("state/save.yaml")).unwrap();
    host::run(world, &["migrate", copy.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    world.pack = Some(copy);
}

#[then(expr = "the save changes only its seed and state_rev")]
fn the_save_changes_only_its_seed_and_state_rev(world: &mut World) {
    let migrated = fs::read_to_string(host::find_pack(world).join("state/save.yaml")).unwrap();
    let shipped = String::from_utf8(world.now_bytes.clone()).unwrap();
    let is_kept = |line: &&str| !line.starts_with("seed:") && !line.starts_with("state_rev:");
    let migrated: Vec<&str> = migrated.lines().filter(is_kept).collect();
    let shipped: Vec<&str> = shipped.lines().filter(is_kept).collect();
    assert_eq!(migrated, shipped);
}

#[when(expr = "aldric's vigor row is taken off the save")]
fn aldrics_vigor_row_is_taken_off(world: &mut World) {
    let pack = host::find_pack(world);
    let mut save = support::read_save_json(pack);
    let rows = save["meters"]["aldric"].as_object_mut().unwrap();
    rows.remove("vigor").expect("aldric had a vigor row");
    support::write_save(pack, &serde_json::from_value(save).unwrap());
}

#[when(expr = "the pack sets vigor's base to {int}")]
fn the_pack_sets_vigors_base(world: &mut World, base: i64) {
    let path = host::find_pack(world).join("rules/meters.yaml");
    let (from, to) = (
        "- id: vigor\n    base: 1\n",
        format!("- id: vigor\n    base: {base}\n"),
    );
    replace_in_file(&path, from, &to);
}

#[when(expr = "the pack drops the path from mill_lane to gate_yard")]
fn the_pack_drops_a_path(world: &mut World) {
    let path = host::find_pack(world).join("world/map.yaml");
    replace_in_file(&path, "  - path: mill_lane -> gate_yard\n", "");
}

#[when(expr = "the pack adds a store room with no path, a chock and a draught meter")]
fn the_pack_adds_a_store_room(world: &mut World) {
    let path = host::find_pack(world).join("world/places/store_room.md");
    let meters = "meters:\n  - id: draught\n    base: 2\n    min: 0\n    base_cap: 3\n    max: 3\n";
    let head = "---\nschema: place\nid: store_room\nitems:\n  chock: 2\nname: Store Room\n";
    fs::write(path, format!("{head}{meters}---\nCrates.\n")).unwrap();
}

#[when(expr = "the pack adds a porter in the shop who holds fatigue")]
fn the_pack_adds_a_porter_who_holds_fatigue(world: &mut World) {
    let pack = host::find_pack(world);
    let body = "schema: modifiers\nmodifiers:\n  - id: fatigue\n    meter: vigor\n";
    fs::write(pack.join("rules/modifiers.yaml"), body).unwrap();
    let porter = "---\nschema: cast\nid: porter\ncontrol_type: npc\nplace: docks_shop\nname: Porter\nidle:\n  eligible: false\n---\nThe porter slumps against a crate.\n";
    fs::write(pack.join("cast/porter.md"), porter).unwrap();
    let defs = support::load_defs(pack);
    support::edit_save(pack, |now| {
        let until = now.world_time + 1000;
        let modifier = Modifier {
            meter_id: defs.modifiers["fatigue"].meter_id.clone(),
            until,
            max_ticks: 1000,
            stacks: vec![-1],
        };
        let porter = entity::Id::Actor("porter".into());
        now.get_mut::<Modifier>(&porter)
            .set("fatigue", Some(modifier))
            .unwrap();
    });
}

#[when(expr = "the pack drops the porter")]
fn the_pack_drops_the_porter(world: &mut World) {
    let pack = host::find_pack(world);
    fs::remove_file(pack.join("cast/porter.md")).unwrap();
    world.pack_files_before = host::read_files(pack);
}

#[when(expr = "harbormouse walks to {word}")]
fn harbormouse_walks_to(world: &mut World, place_id: String) {
    let mut session = super::save::open(host::find_pack(world));
    let harbormouse = "harbormouse".into();
    let presence = Presence {
        players: 1,
        actors_present: vec!["harbormouse".into()],
    };
    let queued = session.queue_player_verb(&presence, &harbormouse, "travel", Some(&place_id));
    queued.unwrap_or_else(|refusal| panic!("{refusal:?}"));
    for _ in 0..10 {
        session.commit_round(&presence).unwrap();
        if read_position_text(session.world(), "harbormouse") == place_id {
            return;
        }
    }
    panic!("harbormouse did not reach {place_id}");
}

#[when(expr = "the pack drops the place {word} and its paths")]
fn the_pack_drops_a_place(world: &mut World, place_id: String) {
    let pack = host::find_pack(world);
    fs::remove_file(pack.join(format!("world/places/{place_id}.md"))).unwrap();
    let map_path = pack.join("world/map.yaml");
    let map = fs::read_to_string(&map_path).unwrap();
    let is_kept =
        |line: &&str| !(line.starts_with("  - path: ") && line.ends_with(&format!(" {place_id}")));
    let kept: Vec<&str> = map.lines().filter(is_kept).collect();
    fs::write(&map_path, format!("{}\n", kept.join("\n"))).unwrap();
    world.pack_files_before = host::read_files(pack);
}

#[then(expr = "harbormouse's map and help answer, and the map leaves out {word}")]
fn harbormouses_map_and_help_answer(world: &mut World, place_id: String) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let harbormouse = "harbormouse".into();
    let entity_id = entity::Id::Actor(Clone::clone(&harbormouse));
    let visits = (session.world().reader()).get::<component::Visit>(&entity_id);
    let has_visit = visits.iter().any(|(visited_id, _)| visited_id == place_id);
    assert!(has_visit, "harbormouse never visited {place_id}");
    let map = session.build_map(&harbormouse).expect("the map answers");
    let place_ids: Vec<&str> = map.iter().map(|place| place.place_id.as_str()).collect();
    assert!(place_ids.contains(&"gate_yard"), "{place_ids:?}");
    assert!(!place_ids.contains(&place_id.as_str()), "{place_ids:?}");
    let help = session.build_help(&Presence::default(), &harbormouse);
    help.expect("help answers");
}

#[then(expr = "{word} is gone, with every row")]
fn the_entity_is_gone(world: &mut World, entity_text: String) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let save = serde_json::to_value(&**session.world()).unwrap();
    let entity_ids = save["entity_ids"].as_array().unwrap();
    assert!(
        !entity_ids.contains(&entity_text.clone().into()),
        "{entity_text} exists"
    );
    for (store_id, rows) in save.as_object().unwrap() {
        assert!(
            rows.get(&entity_text).is_none(),
            "{entity_text} has {store_id}"
        );
    }
}

#[then(expr = "{word}'s vigor is at base {int} and offset {int}")]
fn vigor_is_at(world: &mut World, actor: String, base: i64, offset: i64) {
    let now = replay_world(host::find_pack(world));
    let id = entity::Id::Actor(actor.as_str().into());
    let vigor = now.reader().get::<component::Meter>(&id).get("vigor");
    let got = vigor.map(|vigor| (vigor.base, vigor.offset));
    assert_eq!(got, Some((base, offset)), "{actor}");
}
