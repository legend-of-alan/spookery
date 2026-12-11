use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when};
use spookery_engine::testing::{injected_fault, journal, resume};

use crate::{JournalAtCheckpoint, World};

use super::host;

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
        play(&mut session);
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
        let is_checkpoint = play(&mut session);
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

/// Play a round with no player present. Returns whether it ended at a checkpoint.
fn play(session: &mut spookery_engine::Session) -> bool {
    let output = session
        .play(&spookery_engine::Presence::default())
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
    arm_fault(world, fault_path);
}

#[when(regex = r"^the delete of (bundle-\d+\.jsonl\.gz) fails once$")]
fn the_delete_of_a_bundle_fails_once(world: &mut World, bundle_file: String) {
    let fault_path = host::find_pack(world)
        .join("state/journal")
        .join(bundle_file);
    arm_fault(world, fault_path);
}

#[when(expr = "the delete of the checkpoint file of round {int} fails once")]
fn the_delete_of_a_checkpoint_fails_once(world: &mut World, round_index: u64) {
    let fault_path = find_checkpoint_file(host::find_pack(world), round_index);
    arm_fault(world, fault_path);
}

/// Fail the next fsync or delete of `fault_path` once, and remember it for `the armed fault has
/// fired`.
fn arm_fault(world: &mut World, fault_path: PathBuf) {
    injected_fault::arm(&fault_path);
    world.armed_fault_path = fault_path;
}

#[then(expr = "the armed fault has fired")]
fn the_armed_fault_has_fired(world: &mut World) {
    let fault_path = &world.armed_fault_path;
    assert!(
        !injected_fault::is_armed(fault_path),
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

#[then(expr = "spook verify --quick passes")]
async fn spook_verify_quick_passes(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["verify", "--quick", pack.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}{}", world.stdout, world.stderr);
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
    let ref_path = host::find_pack(world).join("state/journal/verified_ref.json");
    let text =
        fs::read_to_string(&ref_path).unwrap_or_else(|err| panic!("{}: {err}", ref_path.display()));
    let verified_ref: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(verified_ref["round_index"], round_index, "{text}");
}
