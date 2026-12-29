use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when};
use spookery_engine::testing::{injected_fault, journal, resume};

use crate::{JournalAtCheckpoint, World};

use super::host;
use super::pack_copy::replace_in_file;

#[when(expr = "the operator plays {int} rounds with {string}")]
async fn the_operator_plays_n_rounds_with(world: &mut World, count: usize, flags: String) {
    let pack = host::find_pack(world).to_path_buf();
    let mut args = vec!["round", pack.to_str().unwrap()];
    args.extend(flags.split_whitespace());
    for _ in 0..count {
        host::run(world, &args).await;
        assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
        assert_eq!(world.stdout, "", "a round reported a divergence");
    }
}

#[given(expr = "the session has played {int} rounds and been verified")]
fn the_session_has_played_and_been_verified(world: &mut World, count: u64) {
    let pack = host::find_pack(world).to_path_buf();
    let pack = pack.as_path();
    let mut session = resume(pack);
    for _ in 0..count {
        commit_and_read_checkpoint(&mut session);
    }
    drop(session);
    let session = resume(pack);
    assert!(session.divergence().is_none(), "{:?}", session.divergence());
    verification_has_passed_through_round(world, count);
}

#[when(expr = "the session plays {int} rounds trimming after {int}")]
fn the_session_plays_n_rounds_trimming(world: &mut World, count: u64, trim_after: u64) {
    let pack = host::find_pack(world).to_path_buf();
    let mut session = resume(&pack);
    session.set_trim_after(NonZeroU64::new(trim_after));
    for _ in 0..count {
        let is_checkpoint = commit_and_read_checkpoint(&mut session);
        if is_checkpoint {
            world.journals_at_checkpoints.push(JournalAtCheckpoint {
                round_index: session.world().round_index,
                kept_round_indexes: list_kept_round_indexes(&pack),
                file_count: list_checkpoint_files(&pack).len()
                    + journal::list_bundles(&pack).unwrap().len(),
            });
        }
    }
}

/// Commit a round with no player present. Returns whether it ended at a checkpoint.
fn commit_and_read_checkpoint(session: &mut spookery_engine::Session) -> bool {
    let output = session
        .commit_round(&spookery_engine::Presence::default())
        .unwrap_or_else(|err| panic!("round: {err}"));
    output
        .commit
        .expect("the round committed")
        .checkpoint_committed
}

#[then(
    expr = "after every checkpoint the closed bundles held the last {int} rounds or every round played, and at most {int} rounds"
)]
fn after_every_checkpoint_the_bundles_held(world: &mut World, trim_after: u64, max_rounds: u64) {
    assert!(
        !world.journals_at_checkpoints.is_empty(),
        "no checkpoint was committed"
    );
    for journal_at_checkpoint in &world.journals_at_checkpoints {
        let first_needed = journal_at_checkpoint.round_index.saturating_sub(trim_after) + 1;
        let first_kept = journal_at_checkpoint
            .kept_round_indexes
            .first()
            .copied()
            .unwrap_or(0);
        assert!(
            first_kept <= first_needed,
            "after round {} the journal starts at round {first_kept}",
            journal_at_checkpoint.round_index
        );
        assert_eq!(
            journal_at_checkpoint.kept_round_indexes.last(),
            Some(&journal_at_checkpoint.round_index)
        );
        assert!(
            journal_at_checkpoint.kept_round_indexes.len() as u64 <= max_rounds,
            "after round {} the journal holds {:?}",
            journal_at_checkpoint.round_index,
            journal_at_checkpoint.kept_round_indexes
        );
    }
}

#[then(
    expr = "the journal and checkpoint files numbered the same after round {int} as after round {int}"
)]
fn the_files_numbered_the_same(world: &mut World, earlier: u64, later: u64) {
    let count_at = |round_index: u64| {
        let journal_at_checkpoint = world
            .journals_at_checkpoints
            .iter()
            .find(|journal_at_checkpoint| journal_at_checkpoint.round_index == round_index);
        journal_at_checkpoint
            .unwrap_or_else(|| panic!("no checkpoint at round {round_index}"))
            .file_count
    };
    assert_eq!(count_at(earlier), count_at(later));
}

#[then(expr = "the journal holds rounds {int} to {int} in {int} closed bundles and no open bundle")]
fn the_journal_holds_rounds(world: &mut World, first: u64, last: u64, bundle_count: usize) {
    let pack = host::find_pack(world);
    let bundles = journal::list_bundles(pack).unwrap();
    assert!(journal::find_open_bundle(pack).is_none(), "{bundles:?}");
    assert_eq!(bundles.len(), bundle_count, "{bundles:?}");
    assert_eq!(
        list_kept_round_indexes(pack),
        (first..=last).collect::<Vec<_>>()
    );
}

/// `spook run` keeps real time, so a heartbeat may run a round before the first wait or between
/// two. The save file is the latest checkpoint.
#[then(
    expr = "the journal is trimmed to one closed bundle, and verification has passed through the latest checkpoint"
)]
fn the_journal_is_trimmed_to_one_closed_bundle(world: &mut World) {
    let pack = host::find_pack(world);
    let open_bundle = journal::find_open_bundle(pack);
    let bundles = journal::list_bundles(pack).unwrap();
    let closed_bundles = bundles
        .iter()
        .filter(|(_, bundle_path)| Some(bundle_path) != open_bundle.as_ref());
    assert_eq!(closed_bundles.count(), 1, "{bundles:?}");
    let kept = list_kept_round_indexes(pack);
    assert!(kept[0] > 1, "{kept:?}");
    let checkpoint_round = read_save(&pack.join("state/save.yaml")).round_index;
    let verified_round = read_verified_round(pack);
    assert!(
        verified_round >= checkpoint_round,
        "{verified_round} {checkpoint_round}"
    );
}

#[then(expr = "the base is the save at round {int}")]
fn the_base_is_the_save_at_round(world: &mut World, round_index: u64) {
    let base = read_save(&host::find_pack(world).join("state/journal/base.yaml"));
    assert_eq!(base.round_index, round_index);
}

#[then(expr = "no checkpoint file is older than the base")]
fn no_checkpoint_file_is_older_than_the_base(world: &mut World) {
    let pack = host::find_pack(world);
    let base = read_save(&pack.join("state/journal/base.yaml"));
    for checkpoint_path in list_checkpoint_files(pack) {
        let checkpoint = read_save(&checkpoint_path);
        assert!(
            checkpoint.state_rev >= base.state_rev,
            "{}",
            checkpoint_path.display()
        );
    }
}

#[when(expr = "the write of the base fails once")]
fn the_write_of_the_base_fails_once(world: &mut World) {
    let fault_path = host::find_pack(world).join("state/journal/base.yaml.tmp");
    inject_fault(world, fault_path);
}

#[when(regex = r"^removing (bundle-\d+\.jsonl\.gz) fails once$")]
fn removing_a_bundle_fails_once(world: &mut World, bundle_file: String) {
    let fault_path = host::find_pack(world)
        .join("state/journal")
        .join(bundle_file);
    inject_fault(world, fault_path);
}

#[when(expr = "removing the checkpoint file of round {int} fails once")]
fn removing_a_checkpoint_fails_once(world: &mut World, round_index: u64) {
    let fault_path = find_checkpoint_file(host::find_pack(world), round_index);
    inject_fault(world, fault_path);
}

#[when(expr = "storing the manifest of the pack version fails once")]
fn storing_the_manifest_fails_once(world: &mut World) {
    let pack = host::find_pack(world);
    let pack_rev = spookery_engine::loader::hash(pack).unwrap();
    let fault_path = build_version_dir(pack, &pack_rev).join("manifest.json.tmp");
    inject_fault(world, fault_path);
}

/// Fail the next fsync or removal of `fault_path` once, and remember it for `the injected fault
/// has fired`.
fn inject_fault(world: &mut World, fault_path: PathBuf) {
    injected_fault::fail_next(&fault_path);
    world.injected_fault_path = fault_path;
}

#[then(expr = "the injected fault has fired")]
fn the_injected_fault_has_fired(world: &mut World) {
    let fault_path = &world.injected_fault_path;
    assert!(
        injected_fault::has_fired(fault_path),
        "{}",
        fault_path.display()
    );
}

#[when(expr = "the checkpoint file of round {int} is changed")]
fn the_checkpoint_file_is_changed(world: &mut World, round_index: u64) {
    let checkpoint_path = find_checkpoint_file(host::find_pack(world), round_index);
    let mut bytes = fs::read(&checkpoint_path).unwrap();
    bytes.extend(b"# changed\n");
    fs::write(&checkpoint_path, bytes).unwrap();
}

#[when(expr = "the base bytes are remembered")]
fn the_base_bytes_are_remembered(world: &mut World) {
    world.base_bytes = fs::read(host::find_pack(world).join("state/journal/base.yaml")).unwrap();
}

#[then(expr = "the base bytes are unchanged")]
fn the_base_bytes_are_unchanged(world: &mut World) {
    let base_bytes = fs::read(host::find_pack(world).join("state/journal/base.yaml")).unwrap();
    assert!(base_bytes == world.base_bytes, "base.yaml changed");
}

#[when(expr = "the operator opens the pack and closes it")]
fn the_operator_opens_the_pack(world: &mut World) {
    drop(resume(host::find_pack(world)));
}

#[then(expr = "the pack opens with no divergence")]
fn the_pack_opens_with_no_divergence(world: &mut World) {
    let session = resume(host::find_pack(world));
    assert!(session.divergence().is_none(), "{:?}", session.divergence());
}

/// Every round the closed and open bundles hold, oldest first.
fn list_kept_round_indexes(pack: &Path) -> Vec<u64> {
    let lines = journal::read_lines(pack).unwrap();
    let changes = lines.iter().filter_map(|line| match line {
        journal::Line::Change(change) => Some(change),
        journal::Line::Checkpoint(_) => None,
    });
    changes
        .flat_map(|change| change.rounds.iter().map(|round| round.round_index))
        .collect()
}

fn list_checkpoint_files(pack: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(pack.join("state/checkpoints")) else {
        return Vec::new();
    };
    entries.map(|entry| entry.unwrap().path()).collect()
}

fn find_checkpoint_file(pack: &Path, round_index: u64) -> PathBuf {
    let checkpoint_path = list_checkpoint_files(pack)
        .into_iter()
        .find(|checkpoint_path| read_save(checkpoint_path).round_index == round_index);
    checkpoint_path.unwrap_or_else(|| panic!("no checkpoint file at round {round_index}"))
}

fn read_save(save_path: &Path) -> spookery_engine::Save {
    let text = fs::read_to_string(save_path)
        .unwrap_or_else(|err| panic!("{}: {err}", save_path.display()));
    spookery_engine::parse_save(&text)
        .unwrap_or_else(|err| panic!("{}: {err:?}", save_path.display()))
}

#[then(expr = "the pack has {int} checkpoint files")]
fn the_pack_has_n_checkpoint_files(world: &mut World, count: usize) {
    let checkpoint_paths = list_checkpoint_files(host::find_pack(world));
    assert_eq!(checkpoint_paths.len(), count, "{checkpoint_paths:?}");
}

#[then(regex = r"^(bundle-\d+\.jsonl\.gz) is still there$")]
fn the_bundle_is_still_there(world: &mut World, bundle_file: String) {
    let bundle_path = host::find_pack(world)
        .join("state/journal")
        .join(bundle_file);
    assert!(bundle_path.is_file(), "{}", bundle_path.display());
}

#[then(expr = "the checkpoint file of round {int} is still there")]
fn the_checkpoint_file_is_still_there(world: &mut World, round_index: u64) {
    find_checkpoint_file(host::find_pack(world), round_index);
}

#[then(expr = "verification has passed through round {int}")]
fn verification_has_passed_through_round(world: &mut World, round_index: u64) {
    assert_eq!(read_verified_round(host::find_pack(world)), round_index);
}

/// The `round_index` of `verified_ref.json`.
fn read_verified_round(pack: &Path) -> u64 {
    let ref_path = pack.join("state/journal/verified_ref.json");
    let text =
        fs::read_to_string(&ref_path).unwrap_or_else(|err| panic!("{}: {err}", ref_path.display()));
    let verified_ref: serde_json::Value = serde_json::from_str(&text).unwrap();
    verified_ref["round_index"]
        .as_u64()
        .unwrap_or_else(|| panic!("{text}"))
}

#[when(
    expr = "the pack is hotfixed three times, each after {int} rounds, with a one-line rule change and a migrate"
)]
fn the_pack_is_hotfixed_three_times(world: &mut World, round_count: u64) {
    let pack = host::find_pack(world).to_path_buf();
    for success_at in [38, 37, 36] {
        let mut session = resume(&pack);
        for _ in 0..round_count {
            commit_and_read_checkpoint(&mut session);
        }
        drop(session);
        let (from, to) = (
            format!("success_at: {success_at}\n"),
            format!("success_at: {}\n", success_at - 1),
        );
        replace_in_file(&pack.join("rules/verbs.yaml"), &from, &to);
        spookery_engine::migrate_pack(&pack).unwrap();
    }
}

/// The folder the pack version `pack_rev` is stored in.
pub(crate) fn build_version_dir(pack: &Path, pack_rev: &str) -> PathBuf {
    let pack_rev_hex = pack_rev.strip_prefix("blake2s:").expect("a pack_rev");
    pack.join("state/pack_versions").join(pack_rev_hex)
}

/// The hash of each file's content, by the file's path, as the manifest in `version_dir` lists them.
fn read_content_hashes(version_dir: &Path) -> BTreeMap<String, String> {
    let manifest_path = version_dir.join("manifest.json");
    let bytes =
        fs::read(&manifest_path).unwrap_or_else(|err| panic!("{}: {err}", manifest_path.display()));
    serde_json::from_slice(&bytes).unwrap()
}

/// Replace the stored content of `file` in the version at `version_dir` with other content.
pub(crate) fn damage_stored_file(pack: &Path, version_dir: &Path, file: &str) {
    let content_hash = &read_content_hashes(version_dir)[file];
    let content_path = pack.join(format!("state/pack_versions/files/{content_hash}.gz"));
    assert!(content_path.is_file(), "{}", content_path.display());
    fs::write(content_path, journal::gzip_bytes(b"damaged").unwrap()).unwrap();
}

#[when(expr = "a stored file of the pack version is damaged")]
fn a_stored_file_is_damaged(world: &mut World) {
    let pack = host::find_pack(world);
    let pack_rev = spookery_engine::loader::hash(pack).unwrap();
    damage_stored_file(pack, &build_version_dir(pack, &pack_rev), "cast/mira.yaml");
}

#[then(expr = "the pack version is not stored")]
fn the_pack_version_is_not_stored(world: &mut World) {
    let pack = host::find_pack(world);
    let pack_rev = spookery_engine::loader::hash(pack).unwrap();
    let manifest_path = build_version_dir(pack, &pack_rev).join("manifest.json");
    assert!(!manifest_path.exists(), "{}", manifest_path.display());
}

#[then(expr = "state\\/pack_versions holds {int} pack versions, each whole, and no other file")]
fn pack_versions_holds_whole_versions(world: &mut World, count: usize) {
    let versions_dir = host::find_pack(world).join("state/pack_versions");
    let mut version_dirs = list_paths(&versions_dir);
    version_dirs.remove(&versions_dir.join("files"));
    assert_eq!(version_dirs.len(), count, "{version_dirs:?}");
    let mut listed_paths = BTreeSet::new();
    for version_dir in &version_dirs {
        assert_eq!(
            list_paths(version_dir),
            BTreeSet::from([version_dir.join("manifest.json")])
        );
        for (file, content_hash) in read_content_hashes(version_dir) {
            let content_path = versions_dir.join(format!("files/{content_hash}.gz"));
            let bytes = journal::gunzip_bytes(&fs::read(&content_path).unwrap()).unwrap();
            let tagged_hash = journal::compute_blake2s_tagged(&bytes);
            let has_hash = tagged_hash.starts_with(&format!("blake2s:{content_hash}"));
            assert!(has_hash, "{file} is damaged");
            listed_paths.insert(content_path);
        }
    }
    assert_eq!(list_paths(&versions_dir.join("files")), listed_paths);
}

#[then(expr = "state\\/pack_versions holds less than twice the size of one copy of the pack files")]
fn pack_versions_holds_less_than_two_copies(world: &mut World) {
    let pack = host::find_pack(world);
    let count_bytes = |is_counted: fn(&Path) -> bool| -> usize {
        let files = spookery_engine::testing::read_files(pack);
        let counted = files.iter().filter(|(file, _)| is_counted(file));
        counted.map(|(_, bytes)| bytes.len()).sum()
    };
    let stored_bytes = count_bytes(|file| file.starts_with("state/pack_versions"));
    let pack_bytes = count_bytes(|file| !file.starts_with("state"));
    assert!(
        stored_bytes < 2 * pack_bytes,
        "{stored_bytes} bytes stored for {pack_bytes} bytes of pack files"
    );
}

fn list_paths(dir: &Path) -> BTreeSet<PathBuf> {
    let entries = fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    entries.map(|entry| entry.unwrap().path()).collect()
}
