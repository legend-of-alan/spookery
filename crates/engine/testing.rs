//! Helpers for the tests of this crate and of the crates above it.

use std::fs;
use std::path::{Path, PathBuf};

use crate::game::ecs;
use crate::game::entity::component::{Area, Flag, FloorItem, Item, Transform};
use crate::game::pack_defs::entity;
use crate::game::{Presence, Save};
use crate::storage::lock_guard::WriteGuard;

pub use crate::game::entity::component::{Act, PendingAction};
pub use crate::game::pack_defs::PackDefs;

pub mod roll {
    pub use crate::rules::roll::{read_faces, Key};
}

pub mod injected_fault {
    pub use crate::storage::durability::injected_fault::{fail_next, has_fired};
}

/// The intent id of `actor_id`'s habit `local_id` in round `round_index` of world `world_id`.
pub fn build_habit_id(world_id: &str, round_index: u64, actor_id: &str, local_id: &str) -> String {
    crate::intent::Intent::habit(world_id, round_index, &actor_id.into(), local_id).id
}

/// The id of the area `actor_id` is in. Panics when the actor is missing.
pub fn read_area_id(world: &ecs::World<Save>, actor_id: &str) -> String {
    let entity_id = entity::Id::Actor(actor_id.into());
    let area_id = world.reader().get::<Area>(&entity_id).get();
    area_id
        .unwrap_or_else(|| panic!("{actor_id} missing"))
        .to_string()
}

/// The tile `actor_id` stands on and the way they face. Panics when the actor is missing.
pub fn read_transform(world: &ecs::World<Save>, actor_id: &str) -> Transform {
    let entity_id = entity::Id::Actor(actor_id.into());
    let transform = world.reader().get::<Transform>(&entity_id).get();
    transform.unwrap_or_else(|| panic!("{actor_id} missing"))
}

/// The flags `actor_id` holds, in id order. Panics when the actor is missing.
pub fn read_flags(world: &ecs::World<Save>, actor_id: &str) -> Vec<String> {
    let entity_id = entity::Id::Actor(actor_id.into());
    assert!(world.reader().contains(&entity_id), "{actor_id} missing");
    let flags = world.reader().get::<Flag>(&entity_id);
    flags
        .iter()
        .map(|(flag_id, ())| flag_id.to_string())
        .collect()
}

/// Put `actor_id` in `area_id`, on the tile they already have.
pub fn set_area(writer: &mut ecs::Writer<'_, Save>, actor_id: &str, area_id: &str) {
    writer
        .get_mut::<Area>(&entity::Id::Actor(actor_id.into()))
        .set(area_id.into())
        .unwrap();
}

/// Put `actor_id` on tile `position` of the area they are in, facing the way they do.
pub fn set_position(writer: &mut ecs::Writer<'_, Save>, actor_id: &str, position: [i32; 2]) {
    let rotation = read_transform(writer, actor_id).rotation;
    let transform = Transform { position, rotation };
    let entity_id = entity::Id::Actor(actor_id.into());
    let mut transform_mut = writer.get_mut::<Transform>(&entity_id);
    transform_mut.set(transform).unwrap();
}

/// Give `actor_id` one more `item_id`.
pub fn give_item(writer: &mut ecs::Writer<'_, Save>, actor_id: &str, item_id: &str) {
    let entity_id = entity::Id::Actor(actor_id.into());
    let mut items = writer.get_mut::<Item>(&entity_id);
    items.shift(item_id, 1, None).unwrap();
}

/// How many of `item_id` lie in `area_id`, on every tile together.
pub fn count_floor_items(world: &ecs::World<Save>, area_id: &str, item_id: &str) -> u32 {
    let entity_id = entity::Id::Area(area_id.into());
    let floor_items = world.reader().get::<FloorItem>(&entity_id);
    let matching_items = floor_items.iter().filter(|(_, id, _)| *id == item_id);
    matching_items.map(|(.., count)| count).sum()
}

/// Make the count of `item_id` in the whole of `area_id` `count`, by changing the count on tile
/// `2,0`.
pub fn set_floor_item_count(
    writer: &mut ecs::Writer<'_, Save>,
    area_id: &str,
    item_id: &str,
    count: u32,
) {
    let delta = i64::from(count) - i64::from(count_floor_items(writer, area_id, item_id));
    let entity_id = entity::Id::Area(area_id.into());
    let mut floor_items = writer.get_mut::<FloorItem>(&entity_id);
    floor_items.shift([2, 0], item_id, delta, None).unwrap();
}

/// Give `area_id` one more exit to `to_area_id`, from tile `2,0` to tile `2,0`, with `fields`,
/// YAML lines indented as an exit's fields.
pub fn add_exit(pack: &Path, area_id: &str, to_area_id: &str, fields: &str) {
    let path = pack.join(format!("world/areas/{area_id}.yaml"));
    let text = fs::read_to_string(&path).unwrap();
    let exit =
        format!("  - tile: [2, 0]\n    to_area: {to_area_id}\n    to_tile: [2, 0]\n{fields}");
    let exits = if text.contains("\nexits:\n") {
        ""
    } else {
        "exits:\n"
    };
    let (head, tail) = text.split_once("description:").expect("a description");
    fs::write(&path, format!("{head}{exits}{exit}description:{tail}")).unwrap();
}

/// Add `fields`, YAML lines indented as an exit's fields, to the exit of `area_id` that goes to
/// `to_area_id`.
pub fn add_exit_fields(pack: &Path, area_id: &str, to_area_id: &str, fields: &str) {
    let path = pack.join(format!("world/areas/{area_id}.yaml"));
    let text = fs::read_to_string(&path).unwrap();
    let line = format!("    to_area: {to_area_id}\n");
    assert!(
        text.contains(&line),
        "{area_id} has no exit to {to_area_id}"
    );
    fs::write(&path, text.replacen(&line, &format!("{line}{fields}"), 1)).unwrap();
}

/// Give the shared `travel` rule the cost `cost`, a YAML flow map.
pub fn set_travel_cost(pack: &Path, cost: &str) {
    let path = pack.join("rules/verbs.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let line = "      target: exit\n";
    assert!(text.contains(line), "no travel rule");
    fs::write(
        &path,
        text.replacen(line, &format!("{line}    cost: {cost}\n"), 1),
    )
    .unwrap();
}

/// The id of the cast member or area in `defs` whose name is `text`; any other text, such as
/// an id, as written.
pub fn resolve_id(defs: &PackDefs, text: &str) -> String {
    let cast_ids = defs.cast.keys().map(crate::ActorId::as_str);
    let mut ids = cast_ids.chain(defs.areas.keys().map(crate::AreaId::as_str));
    let named_id = ids.find(|id| defs.get_name(id) == Some(text));
    named_id.unwrap_or(text).to_string()
}

/// The verb `player_line` starts with, and the target after it when there is one.
pub fn split_verb_and_target(player_line: &str) -> (&str, Option<&str>) {
    player_line
        .split_once(' ')
        .map_or((player_line, None), |(verb, target)| (verb, Some(target)))
}

/// Each verb `reports` told a player was refused, as `actor CODE`, joined by commas.
pub fn list_refusals<'r>(
    reports: impl IntoIterator<Item = &'r crate::rules::roll::Report>,
) -> String {
    let refused = reports.into_iter().filter_map(|report| match report {
        crate::rules::roll::Report::Refused {
            actor_id, refusal, ..
        } => Some(format!("{actor_id} {}", refusal.code.as_str())),
        crate::rules::roll::Report::Rolled { .. } => None,
    });
    refused.collect::<Vec<_>>().join(", ")
}

/// The sprite sheet a test actor is drawn with, which `docks` ships.
const PLACEHOLDER_SPRITE_SHEET: &str = "{ file: actors/placeholder.png, directions: 5, animations: { idle: { frame_count: 1, fps: 1 }, walk: { frame_count: 1, fps: 1 }, attack: { frame_count: 1, fps: 1 }, hit: { frame_count: 1, fps: 1 }, ko: { frame_count: 1, fps: 1 } } }";

/// Write `cast_yaml` as the cast file of `actor_id`, and give the actor the placeholder sprite
/// sheet.
pub fn add_actor(pack: &Path, actor_id: &str, cast_yaml: &str) {
    fs::write(pack.join(format!("cast/{actor_id}.yaml")), cast_yaml).unwrap();
    let manifest_path = pack.join("assets/manifest.yaml");
    let manifest = fs::read_to_string(&manifest_path).unwrap();
    let (head, rows) = manifest.split_once("actors:\n").unwrap();
    let row = format!("  {actor_id}: {{ sprite_sheet: {PLACEHOLDER_SPRITE_SHEET} }}\n");
    fs::write(manifest_path, format!("{head}actors:\n{row}{rows}")).unwrap();
}

/// Turn off the habits of every NPC of the pack, so a round runs only what is queued. Panics when
/// it finds no habit to turn off.
pub fn turn_off_habits(pack: &Path) {
    let mut has_changed = false;
    for entry in fs::read_dir(pack.join("cast")).unwrap() {
        let cast_path = entry.unwrap().path();
        let text = fs::read_to_string(&cast_path).unwrap();
        let ineligible_text = text.replace("  eligible: true\n", "  eligible: false\n");
        has_changed |= ineligible_text != text;
        fs::write(&cast_path, ineligible_text).unwrap();
    }
    assert!(has_changed, "no cast file has an eligible NPC");
}

/// Let the engine run the habits of the NPC `actor_id`, with `rules_yaml` in place of every rule in
/// its cast file, and match the save to the pack.
pub fn replace_habits(pack: &Path, actor_id: &str, rules_yaml: &str) {
    let cast_path = pack.join(format!("cast/{actor_id}.yaml"));
    let text = fs::read_to_string(&cast_path).unwrap();
    let head = text.split("rules:\n").next().unwrap_or_default();
    let eligible_head = head.replace("  eligible: false\n", "  eligible: true\n");
    assert!(eligible_head.contains("  eligible: true\n"), "{head}");
    fs::write(&cast_path, format!("{eligible_head}rules:\n{rules_yaml}")).unwrap();
    match_save_to_pack(pack);
}

/// Remove `cast_file` and the one-line sprite sheet of its actor, `actor_id`.
pub fn remove_actor(pack: &Path, cast_file: &str, actor_id: &str) {
    fs::remove_file(pack.join(cast_file)).unwrap();
    let manifest_path = pack.join("assets/manifest.yaml");
    let manifest = fs::read_to_string(&manifest_path).unwrap();
    let row_start = format!("  {actor_id}: {{");
    let is_other_row = |line: &&str| !line.starts_with(&row_start);
    let edited_manifest: String = manifest
        .split_inclusive('\n')
        .filter(is_other_row)
        .collect();
    assert_ne!(
        edited_manifest, manifest,
        "{actor_id} has no one-line sprite sheet"
    );
    fs::write(manifest_path, edited_manifest).unwrap();
}

/// Every file under `root` except the pack lock files, by its path from `root`, with its bytes, in
/// path order.
pub fn read_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(dir: &Path, root: &Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                walk(&entry_path, root, files);
            } else if entry_path
                .file_name()
                .is_none_or(|file_name| file_name != ".pack.lock" && file_name != ".pack.rw.lock")
            {
                let relative_path = entry_path.strip_prefix(root).unwrap().to_path_buf();
                files.push((relative_path, fs::read(&entry_path).unwrap()));
            }
        }
    }
    let mut files = Vec::new();
    walk(root, root, &mut files);
    files
}

/// Meter `meter_id` on `entity_id`, its row.
pub fn read_meter(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    entity_id: &crate::game::pack_defs::entity::Id,
    meter_id: &str,
) -> Result<crate::Meter, crate::Reason> {
    let def_and_meter = crate::rules::meter::read_with_def(defs, world, entity_id, meter_id);
    def_and_meter.map(|(_, meter)| meter)
}

/// Meter `meter_id` on `entity_id` as rules read it.
pub fn read_meter_value(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    entity_id: &crate::game::pack_defs::entity::Id,
    meter_id: &str,
) -> Result<i64, crate::Reason> {
    crate::rules::meter::read_value(defs, world, entity_id, meter_id)
}

/// What `actor_id` is doing, read through `Reader::get`.
pub fn read_act(world: &ecs::World<Save>, actor_id: &str) -> Act {
    (world
        .reader()
        .get::<Act>(&entity::Id::Actor(actor_id.into())))
    .get()
    .clone()
}

/// Whether `actor_id` is busy at the save's world time.
pub fn is_busy(world: &ecs::World<Save>, actor_id: &str) -> bool {
    world
        .reader()
        .get::<Act>(&entity::Id::Actor(actor_id.into()))
        .is_busy(world.world_time)
}

/// The write guard of the pack `session` holds the lock on.
pub fn lock_write(session: &crate::session::Session) -> Result<WriteGuard, crate::Reason> {
    crate::storage::lock::take_write(session.root(), session.lock())
}
pub use crate::storage::lock::set_read_wait_handler;
pub use crate::storage::save::RULES_REV;

/// A second handle on the lock file, like the copy a spawned child holds until it execs.
pub fn clone_lock_file(session: &crate::session::Session) -> std::fs::File {
    session.lock().file().try_clone().unwrap()
}

pub mod journal {
    use std::fs;
    use std::path::{Path, PathBuf};

    use crate::storage::bundle;
    use crate::storage::bundle::tip::{self, Tip};
    use crate::storage::journal;
    use crate::storage::journal::line;
    use crate::Reason;

    pub use crate::hash::compute_blake2s_tagged;
    pub use crate::storage::bundle::build_open_path as build_open_bundle_path;
    pub use crate::storage::bundle::find_open as find_open_bundle;
    pub use crate::storage::bundle::{list as list_bundles, read_lines};
    pub use crate::storage::journal::compression::{gunzip_bytes, gzip_bytes};
    pub use crate::storage::journal::line::{find_latest_checkpoint, Line};

    /// Keys of every round line, such as `round-0001`, in order.
    pub fn list_round_keys(pack: &Path) -> Vec<String> {
        let Ok(lines) = read_lines(pack) else {
            return Vec::new();
        };
        let mut keys: Vec<String> = lines
            .iter()
            .filter(|line| matches!(line, line::Line::Change(change) if !change.rounds.is_empty()))
            .map(format_line_key)
            .collect();
        keys.sort();
        keys
    }

    /// The stored line for a line key such as `round-0001` or `migrate-0002`, without a newline.
    pub fn read_line_text(pack: &Path, key: &str) -> Result<String, journal::Error> {
        for (bundle_file, bundle_path) in bundle::list(pack)? {
            let lines = bundle::read_one(&bundle_file, &bundle_path)?;
            let texts = bundle::read_texts(&bundle_file, &bundle_path)?;
            for (line, (stored, _)) in lines.iter().zip(texts) {
                if format_line_key(line) == key {
                    return Ok(stored.trim_end().to_string());
                }
            }
        }
        Err(journal::Error::new(
            Path::new(key),
            Reason::Schema,
            "the journal line is missing",
        ))
    }

    /// The bundle a logical line lives in, so a test can edit that line.
    pub fn find_bundle(pack: &Path, key: &str) -> Result<PathBuf, journal::Error> {
        for (bundle_file, lines) in bundle::read_lines_by_file(pack)? {
            if lines.iter().any(|line| format_line_key(line) == key) {
                return Ok(pack.join("state/journal").join(bundle_file));
            }
        }
        Err(journal::Error::new(
            Path::new(key),
            Reason::Schema,
            "the journal line is missing",
        ))
    }

    /// The key that identifies one line in the bundles: `round-0001` for the line that ends
    /// with round 1, `migrate-0002` for a migrate's line or `checkpoint-0003`.
    fn format_line_key(line: &line::Line) -> String {
        match line {
            line::Line::Change(change) => match change.rounds.last() {
                Some(round) => format!("round-{:04}", round.round_index),
                None => format!("migrate-{:04}", change.state_rev_after),
            },
            line::Line::Checkpoint(checkpoint) => {
                format!("checkpoint-{:04}", checkpoint.round_index)
            }
        }
    }

    /// Change the hash of what round `round_index` showed, in the journal line that holds it.
    pub fn change_what_round_showed(pack: &Path, round_index: u64) {
        let lines = read_lines(pack).unwrap_or_else(|err| panic!("{}", err.detail));
        let found = lines.iter().find_map(|line| match line {
            line::Line::Change(change) => {
                let at =
                    (change.rounds.iter()).position(|round| round.round_index == round_index)?;
                Some((change.rounds.last()?.round_index, at))
            }
            line::Line::Checkpoint(_) => None,
        });
        let (last_round, at) = found.unwrap_or_else(|| panic!("no line holds round {round_index}"));
        rewrite_open_line(pack, &format!("round-{last_round:04}"), |line| {
            let line::Line::Change(change) = line else {
                panic!("the line that holds round {round_index} is not a change line");
            };
            let shown_hash = &mut change.rounds[at].shown_hash;
            assert_ne!(shown_hash, "0000000000000000");
            *shown_hash = "0000000000000000".to_string();
        });
    }

    /// Edit the line `key` names in the open bundle, then commit it and every line after it
    /// again with the save hashes the lines were committed with, so only the edit differs.
    pub fn rewrite_open_line(pack: &Path, key: &str, edit: impl FnOnce(&mut line::Line)) {
        let bundle_path = find_bundle(pack, key).unwrap_or_else(|err| panic!("{}", err.detail));
        let mut edit = Some(edit);
        let encoded = commit_bundle_again(pack, &bundle_path, |line| {
            if format_line_key(line) == key {
                (edit.take().expect("one line has the key"))(line);
            }
        });
        fs::write(&bundle_path, encoded).unwrap_or_else(|err| panic!("write bundle: {err}"));
    }

    /// Edit the stored text of the open bundle at `bundle_path`, as JSONL, and encode its lines
    /// again with the checksums they had. A line whose text changes keeps its old checksum.
    pub fn edit_open_text(bundle_path: &Path, edit: impl FnOnce(String) -> String) {
        let bundle_file = bundle_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let lines = bundle::read_texts(&bundle_file, bundle_path)
            .unwrap_or_else(|err| panic!("{}", err.detail));
        let (text, checksums): (Vec<String>, Vec<String>) = lines.into_iter().unzip();
        let edited = edit(text.concat());
        let (mut text, mut encoded) = (Vec::new(), Vec::new());
        for (stored, checksum) in edited.split_inclusive('\n').zip(checksums) {
            let encoded_line = crate::storage::journal::compression::encode_open_line(
                &mut text, stored, &checksum,
            );
            encoded.extend(encoded_line.unwrap());
        }
        fs::write(bundle_path, encoded).unwrap_or_else(|err| panic!("write bundle: {err}"));
    }

    /// Write the closed bundle at `bundle_path` back as the open bundle beside it, each line with
    /// the checksum it was committed with, as a crash before the close left it.
    pub fn write_closed_as_open(pack: &Path, bundle_path: &Path) -> PathBuf {
        let encoded = commit_bundle_again(pack, bundle_path, |_| {});
        let bundle_file = bundle_path.file_name().unwrap().to_string_lossy();
        let open = bundle_path.with_file_name(bundle_file.replace(bundle::CLOSED, bundle::OPEN));
        fs::write(&open, encoded).unwrap_or_else(|err| panic!("write bundle: {err}"));
        open
    }

    /// The lines of the bundle at `bundle_path`, each after `edit`, committed again as the open
    /// bundle holds them, with the save hash each was committed with.
    fn commit_bundle_again(
        pack: &Path,
        bundle_path: &Path,
        mut edit: impl FnMut(&mut line::Line),
    ) -> Vec<u8> {
        let bundle_file = bundle_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let lines = bundle::read_one(&bundle_file, bundle_path)
            .unwrap_or_else(|err| panic!("{}", err.detail));
        let state_hashes = list_state_hashes(pack, &lines);
        let (first, _) = &bundle::read_texts(&bundle_file, bundle_path).unwrap()[0];
        let start =
            crate::storage::journal::encoding::read_start(first.trim_end()).expect("a start");
        let mut tip = Tip::new(bundle_path.to_path_buf(), start);
        let mut encoded = Vec::new();
        for (mut line, state_hash) in lines.into_iter().zip(state_hashes) {
            edit(&mut line);
            let line = std::slice::from_mut(&mut line);
            encoded.extend(tip::encode_lines(line, &state_hash, &mut tip).expect("encode"));
        }
        encoded
    }

    /// The lines of the bundle at `bundle_path`, in file order.
    pub fn read_bundle(bundle_path: &Path) -> Vec<line::Line> {
        let bundle_file = bundle_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        bundle::read_one(&bundle_file, bundle_path).unwrap_or_else(|err| panic!("{}", err.detail))
    }

    /// The stored text of the open bundle at `bundle_path`, as JSONL.
    pub fn read_open_text(bundle_path: &Path) -> String {
        let bundle_file = bundle_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let lines = bundle::read_texts(&bundle_file, bundle_path)
            .unwrap_or_else(|err| panic!("{}", err.detail));
        lines.into_iter().map(|(stored, _)| stored).collect()
    }

    /// The save hash each of `lines` was committed with, by replaying the journal's rows from
    /// the base.
    fn list_state_hashes(pack: &Path, lines: &[line::Line]) -> Vec<String> {
        let mut save =
            crate::storage::save::parse_bytes(&bundle::read_base(pack).unwrap()).unwrap();
        let mut by_state_rev = std::collections::BTreeMap::new();
        for line in read_lines(pack).unwrap() {
            if let line::Line::Change(change) = &line {
                if change.state_rev_after > save.state_rev {
                    save = crate::storage::save::diff::apply(save, &change.diff).unwrap();
                }
            }
            let yaml = crate::storage::save::emit(&save).unwrap();
            by_state_rev.insert(
                line.state_rev_after(),
                compute_blake2s_tagged(yaml.as_bytes()),
            );
        }
        lines
            .iter()
            .map(|line| by_state_rev[&line.state_rev_after()].clone())
            .collect()
    }
}

pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap_or_else(|err| panic!("mkdir {}: {err}", to.display()));
    for entry in fs::read_dir(from).unwrap_or_else(|err| panic!("read {}: {err}", from.display())) {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            fs::copy(entry.path(), &dest)
                .unwrap_or_else(|err| panic!("copy {}: {err}", entry.path().display()));
        }
    }
}

pub fn create_fresh_dir(label: &str) -> PathBuf {
    let thread: String = format!("{:?}", std::thread::current().id())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    for n in 0..64 {
        let dir = std::env::temp_dir().join(format!(
            "spook-{label}-{}-{thread}-{}-{n}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        if fs::create_dir(&dir).is_ok() {
            return dir;
        }
    }
    panic!("no fresh dir for {label}");
}

/// The docks test pack's `last_round_at`, `2026-01-01T00:00:00Z`, in seconds since the Unix epoch.
pub const DOCKS_LAST_ROUND_UNIX_SECS: u64 = 1_767_225_600;

/// The absolute path of the test pack `name` under `tests/packs`.
pub fn build_pack_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/packs")
        .join(name)
}

/// Copy a test pack from `tests/packs` with its dice pinned: the save's seed is its world id.
pub fn copy_pack(dir: &str, label: &str) -> PathBuf {
    let pack = create_fresh_dir(label);
    copy_dir(&build_pack_dir(dir), &pack);
    let text = fs::read_to_string(pack.join(crate::storage::save::FILE))
        .unwrap_or_else(|err| panic!("read {dir} save: {err}"));
    let mut save =
        crate::storage::save::parse(&text).unwrap_or_else(|err| panic!("load {dir} save: {err:?}"));
    save.seed.clone_from(&save.world_id);
    write_save(&pack, &save);
    pack
}

/// The docks test pack's defs, and its save.
pub fn load_docks() -> (PackDefs, Save) {
    let docks_dir = build_pack_dir("docks");
    let text = fs::read_to_string(docks_dir.join(crate::storage::save::FILE)).expect("the save");
    let save = crate::storage::save::parse(&text).expect("the save reads");
    (crate::loader::run(&docks_dir).expect("the defs load"), save)
}

/// Lock the pack and open its save, for a test that commits rounds on it.
pub fn resume(pack: &Path) -> crate::session::Session {
    let lock = crate::lock::take(pack)
        .unwrap_or_else(|err| panic!("lock::take {}: {err}", pack.display()));
    crate::startup::resume(pack, lock)
        .unwrap_or_else(|err| panic!("startup::resume {}: {err}", pack.display()))
}

/// Commit one round with no player in the session. A failure names the pack's check diagnostics.
pub fn commit_empty_round(pack: &Path) {
    let mut session = resume(pack);
    session
        .commit_round(&Presence::default())
        .unwrap_or_else(|err| {
            let diagnostics: Vec<String> = crate::check::run(pack)
                .iter()
                .map(ToString::to_string)
                .collect();
            panic!(
                "round {}: {err}\n{}",
                pack.display(),
                diagnostics.join("\n")
            )
        });
}

/// Commit one round on `session`, with no player in the session, as round `round_index`.
pub fn commit_round(session: &mut crate::session::Session, round_index: u64) {
    let committed = session.commit_round(&Presence::default()).unwrap();
    assert_eq!(
        committed.commit.map(|output| output.round_index),
        Some(round_index)
    );
}

/// Read the pack's journal and replay all of it.
pub fn replay_pack(
    pack: &Path,
) -> Result<crate::storage::journal::line::Report, crate::storage::journal::divergence::Error> {
    let lines = crate::storage::bundle::read_lines(pack)?;
    let base = crate::storage::bundle::read_base(pack)?;
    crate::storage::journal::line::apply_journal(&lines, &base, None)
}

/// The pack's defs.
pub fn load_defs(pack: &Path) -> PackDefs {
    crate::loader::run(pack).unwrap_or_else(|err| panic!("load pack {}: {err:?}", pack.display()))
}

/// The ECS world the pack's journal replays to.
pub fn replay_world(pack: &Path) -> ecs::World<Save> {
    let report =
        replay_pack(pack).unwrap_or_else(|err| panic!("replay_pack {}: {err}", pack.display()));
    let yaml = std::str::from_utf8(&report.replayed_yaml)
        .unwrap_or_else(|err| panic!("utf-8 {}: {err}", pack.display()));
    let save = crate::storage::save::parse(yaml)
        .unwrap_or_else(|err| panic!("load {}: {err:?}", pack.display()));
    ecs::World::new(save)
}

pub fn write_save(pack: &Path, save: &Save) {
    let path = pack.join(crate::storage::save::FILE);
    let bytes = crate::storage::save::emit(save)
        .unwrap_or_else(|err| panic!("emit {}: {err}", path.display()));
    fs::write(&path, bytes).unwrap_or_else(|err| panic!("write {}: {err}", path.display()));
}

/// Before round 1, spawn each entity the pack's files define and the save lacks, then migrate the
/// save to the pack, keeping its other rows. A pack that does not load is left as it is.
pub fn spawn_and_migrate_before_round_1(pack: &Path, world: &mut ecs::Writer<'_, Save>) {
    let Ok(defs) = crate::loader::run(pack) else {
        return;
    };
    if world.round_index > 0 {
        return;
    }
    let new_ids = &defs.list_entity_def_ids() - world.reader().entity_ids();
    crate::rules::spawn::run(&defs, world, &new_ids).expect("the new entities spawn");
    let pack_rev = crate::loader::hash(pack).expect("the pack files hash");
    crate::migrate::migration::run(&defs, world, pack_rev).expect("the save migrates");
}

/// Edit the pack's save through the writers, with no round open, and write it back stamped with
/// the pack's revision. Before round 1 the save is brought to the pack's files first.
pub fn edit_save(pack: &Path, edit: impl FnOnce(&mut ecs::Writer<'_, Save>)) {
    let path = pack.join(crate::storage::save::FILE);
    let text =
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let save = crate::storage::save::parse(&text)
        .unwrap_or_else(|err| panic!("load {}: {err:?}", path.display()));
    let mut world = ecs::World::new(save);
    spawn_and_migrate_before_round_1(pack, &mut world.writer());
    edit(&mut world.writer());
    world.writer().accept();
    let pack_rev = crate::loader::hash(pack);
    let pack_rev = pack_rev.unwrap_or_else(|err| panic!("rev {}: {err}", pack.display()));
    world.writer().set_pack_rev(pack_rev);
    write_save(pack, &world);
}

/// Match the save to the pack's files: stamped with their revision, and before round 1, when the
/// pack loads, spawned and migrated to them.
pub fn match_save_to_pack(pack: &Path) {
    edit_save(pack, |_| {});
}

pub fn append(path: &Path, extra: &str) {
    let mut text =
        fs::read_to_string(path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    assert!(!text.contains(extra.trim()), "already present in {path:?}");
    if !text.ends_with('\n') && !extra.starts_with('\n') {
        text.push('\n');
    }
    text.push_str(extra);
    fs::write(path, text).unwrap_or_else(|err| panic!("write {}: {err}", path.display()));
}
