//! Helpers for the tests of this crate and of the crates above it.

use std::fs;
use std::path::{Path, PathBuf};

use crate::ecs;
use crate::entity;
use crate::game::component::Position;
use crate::game::{Presence, Save};
use crate::store::lock::WriteGuard;

pub use crate::game::component::{Act, PendingAction};
pub use crate::pack_defs::PackDefs;

pub mod replay {
    pub use crate::replay::apply_journal;
}

pub mod roll {
    pub use crate::rules::roll::{read_faces, Key};
}

/// Where `actor_id` stands, read through `Reader::get`. Panics when they stand nowhere.
pub fn read_position_text(world: &ecs::World<Save>, actor_id: &str) -> String {
    let position_text = world
        .reader()
        .get::<Position>(&entity::Id::Actor(actor_id.into()))
        .get()
        .map(ToString::to_string);
    position_text.unwrap_or_else(|| panic!("{actor_id} stands nowhere"))
}

/// Meter `meter_id` on `entity_id`, its row.
pub fn read_meter(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    entity_id: &crate::entity::Id,
    meter_id: &str,
) -> Result<crate::Meter, crate::Reason> {
    let def_and_meter = crate::rules::meter::read_with_def(defs, world, entity_id, meter_id);
    def_and_meter.map(|(_, meter)| meter)
}

/// Meter `meter_id` on `entity_id` as rules read it.
pub fn read_meter_value(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    entity_id: &crate::entity::Id,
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
    crate::store::lock::take_write(session.root(), session.lock())
}
pub use crate::store::lock::set_read_wait_handler;
pub use crate::store::RULES_REV;

/// A second handle on the lock file, like the copy a spawned child holds until it execs.
pub fn clone_lock_file(session: &crate::session::Session) -> std::fs::File {
    session.lock().file().try_clone().unwrap()
}

pub mod journal {
    use std::fs;
    use std::path::{Path, PathBuf};

    use crate::store::journal::{read_bundle_entries, read_bundle_records, Error};
    use crate::Reason;

    pub use crate::hash::compute_blake2s_tagged;
    pub use crate::store::journal::{
        find_latest_checkpoint, find_open_bundle, gunzip_bytes, gzip_bytes, list_bundles,
        read_bundle_lines, read_records,
    };
    pub use crate::store::line::compute_check;
    pub use crate::store::records::Record;

    /// Keys of every round record, such as `round-0001`, in order.
    pub fn list_round_keys(pack: &Path) -> Vec<String> {
        let Ok(entries) = read_records(pack) else {
            return Vec::new();
        };
        let mut keys: Vec<String> = entries
            .iter()
            .filter(|entry| matches!(entry, Record::Change(line) if !line.rounds.is_empty()))
            .map(format_record_key)
            .collect();
        keys.sort();
        keys
    }

    /// The stored line for a record key such as `round-0001` or `migrate-0002`, without a newline.
    pub fn read_record_line(pack: &Path, key: &str) -> Result<String, Error> {
        for (bundle, path) in list_bundles(pack)? {
            let entries = read_bundle_entries(&bundle, &path)?;
            let lines = read_bundle_lines(&bundle, &path)?;
            for (entry, (stored, _)) in entries.iter().zip(lines) {
                if format_record_key(entry) == key {
                    return Ok(stored.trim_end().to_string());
                }
            }
        }
        Err(Error::new(
            Path::new(key),
            Reason::Schema,
            "the journal record is missing",
        ))
    }

    /// The bundle a logical record lives in, so a test can edit that line.
    pub fn find_bundle(pack: &Path, key: &str) -> Result<PathBuf, Error> {
        for (bundle, entries) in read_bundle_records(pack)? {
            if entries.iter().any(|entry| format_record_key(entry) == key) {
                return Ok(pack.join("state/journal").join(bundle));
            }
        }
        Err(Error::new(
            Path::new(key),
            Reason::Schema,
            "the journal record is missing",
        ))
    }

    /// The key that identifies one record in the bundles: `round-0001` for the line that ends
    /// with round 1, `migrate-0002` for a migrate's line or `checkpoint-0003`.
    fn format_record_key(record: &Record) -> String {
        match record {
            Record::Change(line) => match line.rounds.last() {
                Some(round) => format!("round-{:04}", round.round_index),
                None => format!("migrate-{:04}", line.state_rev_after),
            },
            Record::Checkpoint(checkpoint) => format!("checkpoint-{:04}", checkpoint.round_index),
        }
    }

    /// Edit the line `key` names in the open bundle, then commit it and every line after it
    /// again with the save hashes the lines were committed with, so the chain holds and only the
    /// edit differs.
    pub fn rewrite_open_line(pack: &Path, key: &str, edit: impl FnOnce(&mut Record)) {
        let path = find_bundle(pack, key).unwrap_or_else(|err| panic!("{}", err.detail));
        let bundle = path.file_name().unwrap().to_string_lossy().to_string();
        let entries =
            read_bundle_entries(&bundle, &path).unwrap_or_else(|err| panic!("{}", err.detail));
        let state_hashes = list_state_hashes(pack, &entries);
        let (first, _) = &read_bundle_lines(&bundle, &path).unwrap()[0];
        let mut cursor = crate::store::line::read_start(first.trim_end()).expect("a start");
        let mut edit = Some(edit);
        let (mut text, mut encoded) = (Vec::new(), Vec::new());
        for (mut entry, state_hash) in entries.into_iter().zip(state_hashes) {
            if format_record_key(&entry) == key {
                (edit.take().expect("one line has the key"))(&mut entry);
            }
            let stored = crate::store::line::encode(&entry, &mut cursor).expect("encode");
            let check = compute_check(&cursor.chain, &state_hash);
            let stored = format!("{stored}\n");
            encoded.extend(
                crate::store::line::encode_for_open_bundle(&text, stored.as_bytes(), &check)
                    .unwrap(),
            );
            text.extend(stored.as_bytes());
        }
        fs::write(&path, encoded).unwrap_or_else(|err| panic!("write bundle: {err}"));
    }

    /// Edit the stored text of the open bundle at `path`, as JSONL, and encode its lines again
    /// with the checks they had. A line whose text changes keeps its old check.
    pub fn edit_open_text(path: &Path, edit: impl FnOnce(String) -> String) {
        let bundle = path.file_name().unwrap().to_string_lossy().to_string();
        let lines = read_bundle_lines(&bundle, path).unwrap_or_else(|err| panic!("{}", err.detail));
        let checks: Vec<String> = lines.iter().map(|(_, check)| check.clone()).collect();
        let text: String = lines.into_iter().map(|(stored, _)| stored).collect();
        let edited = edit(text);
        let mut before = Vec::new();
        let mut encoded = Vec::new();
        for (stored, check) in edited.split_inclusive('\n').zip(checks) {
            encoded.extend(
                crate::store::line::encode_for_open_bundle(&before, stored.as_bytes(), &check)
                    .unwrap(),
            );
            before.extend(stored.as_bytes());
        }
        fs::write(path, encoded).unwrap_or_else(|err| panic!("write bundle: {err}"));
    }

    /// Write the closed bundle at `path` back as the open bundle beside it, each line with the
    /// check it was committed with, as a crash before the close left it.
    pub fn write_closed_as_open(pack: &Path, path: &Path) -> PathBuf {
        let bundle = path.file_name().unwrap().to_string_lossy().to_string();
        let entries =
            read_bundle_entries(&bundle, path).unwrap_or_else(|err| panic!("{}", err.detail));
        let lines = read_bundle_lines(&bundle, path).unwrap_or_else(|err| panic!("{}", err.detail));
        let state_hashes = list_state_hashes(pack, &entries);
        let (mut before, mut encoded) = (Vec::new(), Vec::new());
        for ((entry, (stored, _)), state_hash) in entries.iter().zip(lines).zip(state_hashes) {
            let check = compute_check(entry.chain(), &state_hash);
            encoded.extend(
                crate::store::line::encode_for_open_bundle(&before, stored.as_bytes(), &check)
                    .unwrap(),
            );
            before.extend(stored.as_bytes());
        }
        let open = path.with_file_name(
            bundle.replace(crate::store::journal::CLOSED, crate::store::journal::OPEN),
        );
        fs::write(&open, encoded).unwrap_or_else(|err| panic!("write bundle: {err}"));
        open
    }

    /// The records of the bundle at `path`, in file order.
    pub fn read_bundle(path: &Path) -> Vec<Record> {
        let bundle = path.file_name().unwrap().to_string_lossy().to_string();
        read_bundle_entries(&bundle, path).unwrap_or_else(|err| panic!("{}", err.detail))
    }

    /// The stored text of the open bundle at `path`, as JSONL.
    pub fn read_open_text(path: &Path) -> String {
        let bundle = path.file_name().unwrap().to_string_lossy().to_string();
        let lines = read_bundle_lines(&bundle, path).unwrap_or_else(|err| panic!("{}", err.detail));
        lines.into_iter().map(|(stored, _)| stored).collect()
    }

    /// The save hash each of `entries` was committed with, by replaying the journal's rows from
    /// the base.
    fn list_state_hashes(pack: &Path, entries: &[Record]) -> Vec<String> {
        let base = pack.join(crate::store::journal::BASE);
        let base = if base.exists() {
            base
        } else {
            pack.join(crate::store::save::FILE)
        };
        let mut save = crate::store::save::parse_bytes(&fs::read(base).unwrap()).unwrap();
        let mut by_chain = std::collections::BTreeMap::new();
        for record in read_records(pack).unwrap() {
            if let Record::Change(line) = &record {
                if line.state_rev_after > save.state_rev {
                    save = crate::store::rows::apply(save, &line.rows, &line.entries).unwrap();
                }
            }
            let yaml = crate::store::save::emit(&save).unwrap();
            by_chain.insert(
                record.chain().to_string(),
                compute_blake2s_tagged(yaml.as_bytes()),
            );
        }
        entries
            .iter()
            .map(|entry| by_chain[entry.chain()].clone())
            .collect()
    }

    /// A change line's state check, or a checkpoint's save hash.
    pub fn read_check(entry: &Record) -> &str {
        match entry {
            Record::Change(record) => &record.check,
            Record::Checkpoint(record) => &record.state_hash,
        }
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

/// Copy a test pack from `tests/packs` with its dice pinned: the save's seed is its world id.
pub fn copy_pack(dir: &str, label: &str) -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let pack = create_fresh_dir(label);
    copy_dir(&manifest.join("../../tests/packs").join(dir), &pack);
    let text = fs::read_to_string(pack.join(crate::store::save::FILE))
        .unwrap_or_else(|err| panic!("read {dir} save: {err}"));
    let mut save =
        crate::store::save::parse(&text).unwrap_or_else(|err| panic!("load {dir} save: {err:?}"));
    save.seed.clone_from(&save.world_id);
    write_save(&pack, &save);
    pack
}

/// The docks test pack's defs, and its save.
pub fn load_docks() -> (PackDefs, Save) {
    let docks_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/packs/docks");
    let text = fs::read_to_string(docks_dir.join(crate::store::save::FILE)).expect("the save");
    let save = crate::store::save::parse(&text).expect("the save reads");
    (crate::loader::run(&docks_dir).expect("the defs load"), save)
}

/// Lock the pack and open its save, for a test that plays rounds on it.
pub fn resume(pack: &Path) -> crate::session::Session {
    let lock = crate::lock::take(pack)
        .unwrap_or_else(|err| panic!("lock::take {}: {err}", pack.display()));
    crate::startup::resume(pack, lock)
        .unwrap_or_else(|err| panic!("startup::resume {}: {err}", pack.display()))
        .0
}

/// Play one round with no player seated, timed at the save's last round.
pub fn play_empty_round(pack: &Path) {
    let mut session = resume(pack);
    let wall = session.world().last_round_at.clone();
    let played = session.play(&Presence::default(), &wall);
    played.unwrap_or_else(|err| panic!("round {}: {err}", pack.display()));
}

/// Play one round on `session`, with nobody seated, which must commit as round `round_index`.
pub fn play_round(session: &mut crate::session::Session, round_index: u64) {
    let played = session.play(&Presence::default(), "").unwrap();
    assert_eq!(
        played.commit.map(|outcome| outcome.round_index),
        Some(round_index)
    );
}

/// Read the pack's journal and replay all of it.
pub fn replay_pack(pack: &Path) -> Result<crate::replay::Report, crate::replay::Error> {
    let records = crate::store::journal::read_records(pack)?;
    replay::apply_journal(pack, &records, None, None)
}

/// The pack's defs.
pub fn load_defs(pack: &Path) -> PackDefs {
    crate::loader::run(pack).unwrap_or_else(|err| panic!("load pack {}: {err:?}", pack.display()))
}

/// The ECS world the pack's journal replays to.
pub fn replay_world(pack: &Path) -> ecs::World<Save> {
    let report =
        replay_pack(pack).unwrap_or_else(|err| panic!("replay_pack {}: {err}", pack.display()));
    let yaml = std::str::from_utf8(&report.now_yaml)
        .unwrap_or_else(|err| panic!("utf-8 {}: {err}", pack.display()));
    let save = crate::store::save::parse(yaml)
        .unwrap_or_else(|err| panic!("load {}: {err:?}", pack.display()));
    ecs::World::new(save)
}

pub fn write_save(pack: &Path, save: &Save) {
    let path = pack.join(crate::store::save::FILE);
    let bytes = crate::store::save::emit(save)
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
    crate::store::save::migration::run(&defs, world, pack_rev).expect("the save migrates");
}

/// Edit the pack's save through the writers, with no round open, and write it back stamped with
/// the pack's revision. Before round 1 the save is brought to the pack's files first.
pub fn edit_save(pack: &Path, edit: impl FnOnce(&mut ecs::Writer<'_, Save>)) {
    let path = pack.join(crate::store::save::FILE);
    let text =
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let save = crate::store::save::parse(&text)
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
