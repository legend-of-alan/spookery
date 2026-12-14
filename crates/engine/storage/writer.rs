//! Commit a round or a migrate: the journal line, then at a checkpoint the save.

use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::num::NonZeroU64;
use std::path::Path;

use crate::game::ecs;
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::hash::compute_blake2s_tagged;
use crate::storage;
use crate::storage::bundle::tip;
use crate::storage::durability::{fsync_dir, fsync_file, fsync_open_file, refuse_io, write_atomic};
use crate::storage::journal;
use crate::storage::journal::line;
use crate::storage::lock_guard::WriteGuard;
use crate::storage::recovery::close_checkpointed;
use crate::storage::retention;
use crate::storage::save;
use crate::Reason;

pub struct Outcome {
    pub state_rev: u64,
    /// The bundle the round's line went to. `None` while its line is still pending.
    pub journal_path: Option<String>,
    /// The round's index and the world time it ended at.
    pub round_index: u64,
    pub world_time: u64,
    /// Whether the round's line ended with a checkpoint.
    pub checkpoint_committed: bool,
}

/// Commit the round `world` has just played, as `round`, to the pack at `root` under
/// `write_guard`: add it to `pending`, then commit `pending`'s line when it holds `commit_every`
/// rounds or a checkpoint is due, and end that checkpoint, trimming whole bundles while at least
/// the last `trim_after` rounds stay, when it is set. An `Err` takes the round off `pending`
/// and leaves the journal's lines as they were, unless the disk also refuses to cut a failed
/// append back or to flush the cut. Call it before `accept`: the line reads the round's rows from
/// the stores' histories.
pub(crate) fn commit_round(
    root: &Path,
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    round: line::Round,
    pending: &mut line::Pending,
    trim_after: Option<NonZeroU64>,
    write_guard: &WriteGuard,
) -> Result<Outcome, Reason> {
    let started = std::time::Instant::now();
    pending.push(world, round)?;
    let due = is_checkpoint_due(defs.checkpoint_every, world.round_index);
    let is_full = pending.rounds().len() as u64 >= defs.commit_every;
    let journal_path = if due || is_full {
        let committed = commit_line(root, world, pending, due, trim_after, write_guard);
        Some(committed.inspect_err(|_| pending.pop())?)
    } else {
        None
    };
    tracing::info!(
        round_index = world.round_index,
        world_time = world.world_time,
        state_rev = world.state_rev,
        line_committed = journal_path.is_some(),
        checkpoint_committed = due,
        elapsed_ms = started.elapsed().as_millis(),
        "round committed"
    );
    Ok(Outcome {
        state_rev: world.state_rev,
        journal_path,
        round_index: world.round_index,
        world_time: world.world_time,
        checkpoint_committed: due,
    })
}

/// Commit `pending`'s line for `world`, if it holds a round, under `write_guard`.
pub(crate) fn commit_pending(
    root: &Path,
    world: &ecs::World<Save>,
    pending: &mut line::Pending,
    write_guard: &WriteGuard,
) -> Result<(), Reason> {
    if pending.rounds().is_empty() {
        return Ok(());
    }
    commit_line(root, world, pending, false, None, write_guard)?;
    tracing::info!(state_rev = world.state_rev, "pending line committed");
    Ok(())
}

/// Commit `pending`'s line for `world`, which has played every round of it, then, when
/// `checkpoint` is set, a checkpoint of `world` and its save, then a trim of whole bundles while at
/// least the last `trim_after` rounds stay, when that is set. Returns the bundle the line went to.
/// `pending` starts the next line only once the line is appended.
fn commit_line(
    root: &Path,
    world: &ecs::World<Save>,
    pending: &mut line::Pending,
    checkpoint: bool,
    trim_after: Option<NonZeroU64>,
    write_guard: &WriteGuard,
) -> Result<String, Reason> {
    warn_if_left_open(close_checkpointed(root, write_guard));
    let save_bytes = save::emit(world)?.into_bytes();
    let state_hash = compute_blake2s_tagged(&save_bytes);
    let (change, header) = pending.build_change(world)?;
    let round_index_before = world.round_index - change.rounds.len() as u64;
    let mut tip = tip::read(root, change.state_rev_before, round_index_before)
        .map_err(|error| error.reason)?;
    if pending
        .state_hash()
        .is_some_and(|state_hash| !tip.follows(state_hash))
    {
        return Err(Reason::JournalDiverged);
    }
    let mut lines = vec![line::Line::Change(change)];
    if checkpoint {
        lines.push(line::build_checkpoint(
            world.round_index,
            world.state_rev,
            &state_hash,
        ));
    }
    let payload = tip::encode_lines(&mut lines, &state_hash, &mut tip)?;
    let mut journal_path = append_to_bundle(root, &tip.bundle_path, &payload, write_guard)?;
    pending.restart_after(world.state_rev, header, &state_hash);
    if let [_, line::Line::Checkpoint(committed)] = lines.as_slice() {
        let end_result = store_checkpoint(root, &save_bytes, committed, write_guard)
            .and_then(|()| close_checkpointed(root, write_guard));
        if warn_if_left_open(end_result) {
            journal_path = journal_path.replace(storage::bundle::OPEN, storage::bundle::CLOSED);
            if let Some(trim_after) = trim_after {
                warn_if_untrimmed(retention::trim(root, trim_after, write_guard));
            }
        }
    }
    Ok(journal_path)
}

/// Commit a migrate's `change` for `world`, the save it migrates to, as one change line. A hand
/// edit of the latest checkpoint is in the line as rows, so `restored_save` puts that
/// checkpoint's bytes back in `save.yaml` after it, under `write_guard`.
pub(crate) fn commit_migrate(
    root: &Path,
    world: &ecs::World<Save>,
    change: line::Change,
    restored_save: Option<&[u8]>,
    write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let save_bytes = save::emit(world)?.into_bytes();
    let state_hash = compute_blake2s_tagged(&save_bytes);
    warn_if_left_open(close_checkpointed(root, write_guard));
    let mut tip = tip::read(root, change.state_rev_before, world.round_index)
        .map_err(|error| error.reason)?;
    let mut lines = [line::Line::Change(change)];
    let payload = tip::encode_lines(&mut lines, &state_hash, &mut tip)?;
    append_to_bundle(root, &tip.bundle_path, &payload, write_guard)?;
    if let Some(bytes) = restored_save {
        save::file::write(root, bytes)?;
    }
    tracing::info!(
        pack_rev = world.pack_rev.as_str(),
        state_rev = world.state_rev,
        "pack migrated"
    );
    Ok(())
}

/// Record that a verification passed through the line `verified_ref` names, under `write_guard`.
pub(crate) fn write_verified_ref(
    root: &Path,
    verified_ref: &journal::refs::VerifiedRef,
    _write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let json = serde_json::to_string(verified_ref).map_err(|_| Reason::Schema)?;
    write_atomic(&root.join(journal::refs::VERIFIED_FILE), json.as_bytes())
}

fn is_checkpoint_due(every: u64, round_index: u64) -> bool {
    every > 0 && round_index > 0 && round_index.is_multiple_of(every)
}

/// Append `payload` to the bundle at `bundle_path`. The caller closed every checkpointed bundle
/// before it read the tip.
fn append_to_bundle(
    root: &Path,
    bundle_path: &Path,
    payload: &[u8],
    _write_guard: &WriteGuard,
) -> Result<String, Reason> {
    if let Some(parent) = bundle_path.parent() {
        fs::create_dir_all(parent).map_err(refuse_io)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(bundle_path)
        .map_err(refuse_io)?;
    let len_before_bytes = file.seek(SeekFrom::End(0)).map_err(refuse_io)?;
    let append_result = file
        .write_all(payload)
        .map_err(refuse_io)
        .and_then(|()| fsync_open_file(&file, bundle_path))
        .and_then(|()| match bundle_path.parent() {
            Some(parent) if len_before_bytes == 0 => fsync_dir(parent),
            _ => Ok(()),
        });
    if let Err(reason) = append_result {
        file.set_len(len_before_bytes).map_err(refuse_io)?;
        fsync_open_file(&file, bundle_path)?;
        return Err(reason);
    }
    Ok(bundle_path
        .strip_prefix(root)
        .unwrap_or(bundle_path)
        .to_string_lossy()
        .replace('\\', "/"))
}

/// Write `checkpoint` as the latest checkpoint ref, the base when there is none yet, and
/// `save_bytes`, the save it stamps, as `save.yaml` and its checkpoint file. `checkpoint` is
/// already durable in the journal, so its round stays committed when this fails.
fn store_checkpoint(
    root: &Path,
    save_bytes: &[u8],
    checkpoint: &line::Checkpoint,
    _write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let state_rev = checkpoint.state_rev;
    let json = serde_json::to_string(&journal::refs::LatestCheckpoint {
        rules_rev: crate::storage::save::RULES_REV,
        state_rev,
        round_index: checkpoint.round_index,
        state_hash: checkpoint.state_hash.clone(),
    })
    .map_err(|_| Reason::Schema)?;
    write_atomic(
        &root.join(journal::refs::LATEST_CHECKPOINT_FILE),
        json.as_bytes(),
    )?;
    let save_path = root.join(save::FILE);
    let base_path = root.join(storage::bundle::BASE_FILE);
    if !base_path.is_file() {
        fs::copy(&save_path, &base_path).map_err(refuse_io)?;
        fsync_file(&base_path)?;
        if let Some(parent) = base_path.parent() {
            fsync_dir(parent)?;
        }
    }
    let checkpoint_path = storage::bundle::build_checkpoint_path(root, state_rev);
    if let Some(parent) = checkpoint_path.parent() {
        fs::create_dir_all(parent).map_err(refuse_io)?;
    }
    save::file::write(root, save_bytes)?;
    write_atomic(&checkpoint_path, save_bytes)?;
    Ok(())
}

/// A checkpointed bundle that could not be closed stays open, and the next commit closes it.
/// Returns whether it closed.
fn warn_if_left_open(closed: Result<(), Reason>) -> bool {
    if let Err(code) = &closed {
        tracing::warn!(code = %code, "a checkpointed journal bundle stays open until the next commit");
    }
    closed.is_ok()
}

/// Log the trim's error at `warn`. A failed trim leaves the journal untrimmed, and the next
/// checkpoint trims again.
fn warn_if_untrimmed(trimmed: Result<(), Reason>) {
    if let Err(code) = trimmed {
        tracing::warn!(code = %code, "the journal stays untrimmed until the next checkpoint");
    }
}

/// Write `save.yaml` and the checkpoint file for a checkpoint that is already in the
/// journal, then close that bundle. The next round can then start a new file.
pub(crate) fn write_latest_checkpoint(
    root: &Path,
    world: &ecs::World<Save>,
    write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let Some(bundle_path) = storage::bundle::find_open(root) else {
        return Ok(());
    };
    let Some(checkpoint) = storage::bundle::read_trailing_checkpoint(&bundle_path) else {
        return Ok(());
    };
    let save_bytes = save::emit(world)?.into_bytes();
    if compute_blake2s_tagged(&save_bytes) != checkpoint.state_hash {
        return Ok(());
    }
    let save_path = root.join(save::FILE);
    let checkpoint_path = storage::bundle::build_checkpoint_path(root, checkpoint.state_rev);
    let save_matches = storage::bundle::hashes_to(&save_path, &checkpoint.state_hash);
    let checkpoint_matches = storage::bundle::hashes_to(&checkpoint_path, &checkpoint.state_hash);
    if !save_matches || !checkpoint_matches {
        store_checkpoint(root, &save_bytes, &checkpoint, write_guard)?;
    }
    warn_if_left_open(close_checkpointed(root, write_guard));
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use crate::storage::durability;
    use crate::testing::{commit_round, copy_pack};

    #[test]
    fn a_failed_gzip_keeps_the_round_and_the_next_commit_starts_a_bundle() {
        let root = copy_pack("docks", "gzip-fail");
        set_checkpoint_every(&root, 1);
        let mut session = crate::testing::resume(&root);
        durability::injected_fault::fail_next(&root.join("state/journal/bundle-0000.jsonl.gz.tmp"));
        commit_round(&mut session, 1);
        let open_lines = crate::storage::bundle::read_open_lines(&root).unwrap();
        let round_rev = open_lines.iter().rev().find_map(|line| match line {
            crate::storage::journal::line::Line::Change(change) => Some(change.state_rev_after),
            crate::storage::journal::line::Line::Checkpoint(_) => None,
        });
        let checkpoint =
            crate::storage::journal::line::find_latest_checkpoint(&open_lines).unwrap();
        assert_eq!(session.world().state_rev, round_rev.unwrap());
        assert_eq!(session.world().state_rev, checkpoint.state_rev);
        assert!(root.join("state/journal/bundle-0000.frames").is_file());
        assert!(!root.join("state/journal/bundle-0000.jsonl.gz").is_file());

        commit_round(&mut session, 2);
        let bundles = crate::storage::bundle::read_lines_by_file(&root).unwrap();
        assert_eq!(bundles.len(), 2, "{bundles:?}");
        for (bundle, lines) in &bundles {
            let checkpoints = lines
                .iter()
                .filter(|line| matches!(line, crate::storage::journal::line::Line::Checkpoint(_)))
                .count();
            assert_eq!(checkpoints, 1, "{bundle}");
        }
        assert!(root.join("state/journal/bundle-0000.jsonl.gz").is_file());
        assert!(!root.join("state/journal/bundle-0000.frames").exists());
        assert!(root.join("state/journal/bundle-0001.jsonl.gz").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_save_stays_committed_and_the_next_commit_starts_a_bundle() {
        let root = copy_pack("docks", "save-fail");
        set_checkpoint_every(&root, 2);
        let mut session = crate::testing::resume(&root);
        commit_round(&mut session, 1);

        durability::injected_fault::fail_next(&root.join("state/save.yaml.tmp"));
        commit_round(&mut session, 2);
        let open_lines = crate::storage::bundle::read_open_lines(&root).unwrap();
        let checkpoint =
            crate::storage::journal::line::find_latest_checkpoint(&open_lines).unwrap();
        assert_eq!(session.world().state_rev, checkpoint.state_rev);

        commit_round(&mut session, 3);
        let bundles = crate::storage::bundle::read_lines_by_file(&root).unwrap();
        assert_eq!(bundles.len(), 2, "{bundles:?}");
        let (first_bundle, first_lines) = &bundles[0];
        let (second_bundle, second_lines) = &bundles[1];
        assert_eq!(count_checkpoints(first_lines), 1, "{first_bundle}");
        assert_eq!(count_checkpoints(second_lines), 0, "{second_bundle}");
        assert!(second_lines
            .iter()
            .any(|line| { line.round_index() == Some(3) && line.changes_state() }));
        let saved = fs::read(root.join("state/save.yaml")).unwrap();
        let kept = crate::storage::journal::line::find_latest_checkpoint(first_lines).unwrap();
        assert_eq!(crate::hash::compute_blake2s_tagged(&saved), kept.state_hash);
        let checkpoint_path = crate::storage::bundle::build_checkpoint_path(&root, kept.state_rev);
        assert_eq!(fs::read(checkpoint_path).unwrap(), saved);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_bundle_sync_leaves_the_bundle_unchanged_and_the_pack_reopens_and_verifies() {
        let root = copy_pack("docks", "bundle-sync-fail");
        let mut session = crate::testing::resume(&root);
        commit_round(&mut session, 1);
        let state_rev = session.world().state_rev;
        let bundle_path = crate::storage::bundle::build_next_path(&root);
        let bundle_bytes = fs::read(&bundle_path).unwrap();

        durability::injected_fault::fail_next(&bundle_path);
        let committed = session.commit_round(&crate::Presence::default());
        assert_eq!(committed.err(), Some(crate::Reason::StoreIo));
        assert_eq!(session.world().state_rev, state_rev);
        assert_eq!(fs::read(&bundle_path).unwrap(), bundle_bytes);

        commit_round(&mut session, 2);
        drop(session);
        let resumed = crate::testing::resume(&root);
        assert_eq!(resumed.world().round_index, 2);
        drop(resumed);
        crate::verification::journal::run(&root, None).unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    fn count_checkpoints(lines: &[crate::storage::journal::line::Line]) -> usize {
        lines
            .iter()
            .filter(|line| matches!(line, crate::storage::journal::line::Line::Checkpoint(_)))
            .count()
    }

    fn set_checkpoint_every(root: &Path, every: u64) {
        let path = root.join("pack.yaml");
        let mut text = fs::read_to_string(&path).unwrap();
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("checkpoint_every: {every}\n"));
        fs::write(path, text).unwrap();
        crate::testing::match_save_to_pack(root);
    }
}
