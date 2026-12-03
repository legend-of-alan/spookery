//! Commit a round or a migrate: the journal line, then at a checkpoint the save.

use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use crate::ecs;
use crate::game::Save;
use crate::hash::compute_blake2s_tagged;
use crate::pack_defs::PackDefs;
use crate::store::durability::{fsync_dir, fsync_file, fsync_open_file, refuse_io, write_atomic};
use crate::store::journal;
use crate::store::line;
use crate::store::lock::{self, PackGuard, WriteGuard};
use crate::store::records::{self, ChangeRecord, PendingLine, RoundRecord};
use crate::store::recovery::close_checkpointed;
use crate::store::save;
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

/// Commit the round `world` has just played, as `record`, to the pack at `root` under
/// `write_guard`: add it to `pending`, then commit `pending`'s line when it holds `commit_every`
/// rounds or a checkpoint is due, and end that checkpoint. An `Err` takes the round off `pending`
/// and leaves the journal's records as they were, unless the disk also refuses to cut a failed
/// append back or to flush the cut. Call it before `accept`: the line reads the round's rows from
/// the stores' histories.
pub(crate) fn commit_round(
    root: &Path,
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    record: RoundRecord,
    pending: &mut PendingLine,
    write_guard: &WriteGuard,
) -> Result<Outcome, Reason> {
    let started = std::time::Instant::now();
    pending.push(world, record)?;
    let due = is_checkpoint_due(defs.checkpoint_every, world.round_index);
    let is_full = pending.rounds().len() as u64 >= defs.commit_every;
    let journal_path = if due || is_full {
        let committed = commit_line(root, world, pending, due, write_guard);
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
    pending: &mut PendingLine,
    write_guard: &WriteGuard,
) -> Result<(), Reason> {
    if pending.rounds().is_empty() {
        return Ok(());
    }
    commit_line(root, world, pending, false, write_guard)?;
    tracing::info!(state_rev = world.state_rev, "pending line committed");
    Ok(())
}

/// Commit `pending`'s line for `world`, which has played every round of it, then, when
/// `checkpoint` is set, a checkpoint of `world` and its save. Returns the bundle the line went to.
/// `pending` starts the next line only once the line is appended.
fn commit_line(
    root: &Path,
    world: &ecs::World<Save>,
    pending: &mut PendingLine,
    checkpoint: bool,
    write_guard: &WriteGuard,
) -> Result<String, Reason> {
    warn_if_left_open(close_checkpointed(root, write_guard));
    let save_bytes = save::emit(world)?.into_bytes();
    let state_hash = compute_blake2s_tagged(&save_bytes);
    let (record, header) = pending.build_line(world)?;
    let round_index_before = world.round_index - record.rounds.len() as u64;
    let mut tip = journal::read_tip(root, record.state_rev_before, round_index_before)
        .map_err(|error| error.reason)?;
    if let (Some(state_hash), Some(check)) = (pending.state_hash(), tip.last_check()) {
        if line::compute_check(tip.chain(), state_hash) != check {
            return Err(Reason::JournalDiverged);
        }
    }
    let mut entries = vec![records::Record::Change(record)];
    if checkpoint {
        entries.push(journal::build_checkpoint(
            world.round_index,
            world.state_rev,
            &state_hash,
        ));
    }
    let payload = journal::commit(&mut entries, &state_hash, &mut tip)?;
    let mut journal_path = append_to_bundle(root, &tip.path, &payload, write_guard)?;
    pending.restart_after(world.state_rev, header, &state_hash);
    if checkpoint {
        let end_result = end_checkpoint(root, world, &save_bytes, tip.chain(), write_guard);
        if warn_if_left_open(end_result) {
            journal_path = journal_path.replace(journal::OPEN, journal::CLOSED);
        }
    }
    Ok(journal_path)
}

/// Commit a migrate's `record` for `world`, the save it migrates to, as one change line. A hand
/// edit of the latest checkpoint is in the line as rows, so `restored_save` puts that
/// checkpoint's bytes back in `save.yaml` after it. The caller holds the pack lock.
pub(crate) fn commit_migrate(
    root: &Path,
    world: &ecs::World<Save>,
    record: ChangeRecord,
    restored_save: Option<&[u8]>,
    pack_guard: &PackGuard,
) -> Result<(), Reason> {
    let save_bytes = save::emit(world)?.into_bytes();
    let state_hash = compute_blake2s_tagged(&save_bytes);
    let write_guard = lock::take_write(root, pack_guard)?;
    warn_if_left_open(close_checkpointed(root, &write_guard));
    let mut tip = journal::read_tip(root, record.state_rev_before, world.round_index)
        .map_err(|error| error.reason)?;
    let mut entries = [records::Record::Change(record)];
    let payload = journal::commit(&mut entries, &state_hash, &mut tip)?;
    append_to_bundle(root, &tip.path, &payload, &write_guard)?;
    if let Some(bytes) = restored_save {
        write_atomic(&root.join(save::FILE), bytes)?;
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
    verified_ref: &records::VerifiedRef,
    _write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let json = serde_json::to_string(verified_ref).map_err(|_| Reason::Schema)?;
    write_atomic(&root.join(journal::VERIFIED_REF), json.as_bytes())
}

fn is_checkpoint_due(every: u64, round_index: u64) -> bool {
    every > 0 && round_index > 0 && round_index.is_multiple_of(every)
}

/// Append `payload` to the bundle at `path`. The caller closed every checkpointed bundle before
/// it read the tip.
fn append_to_bundle(
    root: &Path,
    path: &Path,
    payload: &[u8],
    _write_guard: &WriteGuard,
) -> Result<String, Reason> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(refuse_io)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(refuse_io)?;
    let len_before_bytes = file.seek(SeekFrom::End(0)).map_err(refuse_io)?;
    let append_result = file
        .write_all(payload)
        .map_err(refuse_io)
        .and_then(|()| fsync_open_file(&file, path))
        .and_then(|()| match path.parent() {
            Some(parent) if len_before_bytes == 0 => fsync_dir(parent),
            _ => Ok(()),
        });
    if let Err(reason) = append_result {
        file.set_len(len_before_bytes).map_err(refuse_io)?;
        fsync_open_file(&file, path)?;
        return Err(reason);
    }
    Ok(path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/"))
}

fn store_checkpoint(
    root: &Path,
    save_bytes: &[u8],
    state_rev: u64,
    round_index: u64,
    chain: &str,
    _write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let json = serde_json::to_string(&journal::LatestCheckpointRef {
        rules_rev: crate::store::RULES_REV,
        state_rev,
        round_index,
        state_hash: compute_blake2s_tagged(save_bytes),
        chain: chain.to_string(),
    })
    .map_err(|_| Reason::Schema)?;
    write_atomic(&root.join(journal::LATEST_CHECKPOINT_REF), json.as_bytes())?;
    let save_path = root.join(save::FILE);
    let base_path = root.join(journal::BASE);
    if !base_path.is_file() {
        fs::copy(&save_path, &base_path).map_err(refuse_io)?;
        fsync_file(&base_path)?;
        if let Some(parent) = base_path.parent() {
            fsync_dir(parent)?;
        }
    }
    let checkpoint_path = journal::build_checkpoint_path(root, state_rev);
    if let Some(parent) = checkpoint_path.parent() {
        fs::create_dir_all(parent).map_err(refuse_io)?;
    }
    write_atomic(&save_path, save_bytes)?;
    write_atomic(&checkpoint_path, save_bytes)?;
    Ok(())
}

/// The journal line is already durable. An error means `save.yaml` or the gzip did
/// not land. The round stays committed either way.
fn end_checkpoint(
    root: &Path,
    world: &ecs::World<Save>,
    save_bytes: &[u8],
    chain: &str,
    write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let (rev, round) = (world.state_rev, world.round_index);
    store_checkpoint(root, save_bytes, rev, round, chain, write_guard)?;
    close_checkpointed(root, write_guard)
}

/// A checkpointed bundle that could not be closed stays open, and the next commit closes it.
/// Returns whether it closed.
fn warn_if_left_open(closed: Result<(), Reason>) -> bool {
    if let Err(code) = &closed {
        tracing::warn!(code = %code, "a checkpointed journal bundle stays open until the next commit");
    }
    closed.is_ok()
}

/// Write `save.yaml` and the checkpoint file for a checkpoint that is already in the
/// journal, then close that bundle. The next round can then start a new file.
pub(crate) fn write_latest_checkpoint(
    root: &Path,
    world: &ecs::World<Save>,
    write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let Some(bundle_path) = journal::find_open_bundle(root) else {
        return Ok(());
    };
    let Some(checkpoint) = journal::read_trailing_checkpoint(&bundle_path) else {
        return Ok(());
    };
    let save_bytes = save::emit(world)?.into_bytes();
    if compute_blake2s_tagged(&save_bytes) != checkpoint.state_hash {
        return Ok(());
    }
    let save_path = root.join(save::FILE);
    let checkpoint_path = journal::build_checkpoint_path(root, checkpoint.state_rev);
    let save_matches = journal::hashes_to(&save_path, &checkpoint.state_hash);
    let checkpoint_matches = journal::hashes_to(&checkpoint_path, &checkpoint.state_hash);
    if !save_matches || !checkpoint_matches {
        store_checkpoint(
            root,
            &save_bytes,
            checkpoint.state_rev,
            checkpoint.round_index,
            &checkpoint.chain,
            write_guard,
        )?;
    }
    warn_if_left_open(close_checkpointed(root, write_guard));
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use crate::store::durability;
    use crate::testing::{copy_pack, play_round};

    #[test]
    fn a_failed_gzip_keeps_the_round_and_the_next_commit_starts_a_bundle() {
        let root = copy_pack("docks", "gzip-fail");
        let _clear = durability::injected_fault::Guard;
        set_checkpoint_every(&root, 1);
        let mut session = crate::testing::resume(&root);
        durability::injected_fault::arm(".jsonl.gz.tmp");
        play_round(&mut session, 1);
        let open_records = crate::store::journal::read_open_records(&root).unwrap();
        let round_rev = open_records.iter().rev().find_map(|entry| match entry {
            crate::store::records::Record::Change(record) => Some(record.state_rev_after),
            crate::store::records::Record::Checkpoint(_) => None,
        });
        let checkpoint = crate::store::journal::find_latest_checkpoint(&open_records).unwrap();
        assert_eq!(session.world().state_rev, round_rev.unwrap());
        assert_eq!(session.world().state_rev, checkpoint.state_rev);
        assert!(root.join("state/journal/bundle-0000.frames").is_file());
        assert!(!root.join("state/journal/bundle-0000.jsonl.gz").is_file());

        play_round(&mut session, 2);
        let bundles = crate::store::journal::read_bundle_records(&root).unwrap();
        assert_eq!(bundles.len(), 2, "{bundles:?}");
        for (bundle, entries) in &bundles {
            let checkpoints = entries
                .iter()
                .filter(|entry| matches!(entry, crate::store::records::Record::Checkpoint(_)))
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
        let _clear = durability::injected_fault::Guard;
        set_checkpoint_every(&root, 2);
        let mut session = crate::testing::resume(&root);
        play_round(&mut session, 1);

        durability::injected_fault::arm("save.yaml.tmp");
        play_round(&mut session, 2);
        let open_records = crate::store::journal::read_open_records(&root).unwrap();
        let checkpoint = crate::store::journal::find_latest_checkpoint(&open_records).unwrap();
        assert_eq!(session.world().state_rev, checkpoint.state_rev);

        play_round(&mut session, 3);
        let bundles = crate::store::journal::read_bundle_records(&root).unwrap();
        assert_eq!(bundles.len(), 2, "{bundles:?}");
        let (first_bundle, first_entries) = &bundles[0];
        let (second_bundle, second_entries) = &bundles[1];
        assert_eq!(count_checkpoints(first_entries), 1, "{first_bundle}");
        assert_eq!(count_checkpoints(second_entries), 0, "{second_bundle}");
        assert!(second_entries
            .iter()
            .any(|entry| { entry.round_index() == Some(3) && entry.changes_state() }));
        let saved = fs::read(root.join("state/save.yaml")).unwrap();
        let kept = crate::store::journal::find_latest_checkpoint(first_entries).unwrap();
        assert_eq!(crate::hash::compute_blake2s_tagged(&saved), kept.state_hash);
        let snap = crate::store::journal::build_checkpoint_path(&root, kept.state_rev);
        assert_eq!(fs::read(snap).unwrap(), saved);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_bundle_sync_leaves_the_bundle_unchanged_and_the_pack_reopens_and_verifies() {
        let root = copy_pack("docks", "bundle-sync-fail");
        let _clear = durability::injected_fault::Guard;
        let mut session = crate::testing::resume(&root);
        play_round(&mut session, 1);
        let state_rev = session.world().state_rev;
        let bundle_path = crate::store::journal::build_next_bundle_path(&root);
        let bundle_bytes = fs::read(&bundle_path).unwrap();

        durability::injected_fault::arm(".frames");
        let played = session.play(&crate::Presence::default(), "");
        assert_eq!(played.err(), Some(crate::Reason::StoreIo));
        assert_eq!(session.world().state_rev, state_rev);
        assert_eq!(fs::read(&bundle_path).unwrap(), bundle_bytes);

        play_round(&mut session, 2);
        drop(session);
        let resumed = crate::testing::resume(&root);
        assert_eq!(resumed.world().round_index, 2);
        drop(resumed);
        crate::verification::run(&root, None).unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    fn count_checkpoints(entries: &[crate::store::records::Record]) -> usize {
        entries
            .iter()
            .filter(|entry| matches!(entry, crate::store::records::Record::Checkpoint(_)))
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
