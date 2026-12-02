//! Commit a round or a migrate: the journal record, then at a checkpoint the save.

use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use crate::diagnostic;
use crate::ecs;
use crate::game::Save;
use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::pack_defs::PackDefs;
use crate::store::durability::{fsync_dir, fsync_file, fsync_open_file, refuse_io, write_atomic};
use crate::store::journal;
use crate::store::lock::{self, PackGuard, WriteGuard};
use crate::store::records::{self, RoundRecord};
use crate::store::recovery::close_checkpointed;
use crate::store::save;
use crate::Reason;

pub struct Outcome {
    pub state_rev: u64,
    pub journal_path: String,
    /// The committed round's index and the world time it ended at.
    pub round_index: u64,
    pub world_time: u64,
}

/// Commit the round played on `world` to the pack at `root` under `write_guard`: append it, then
/// end a due checkpoint. An `Err` leaves the journal's records as they were, unless the disk also
/// refuses to cut a failed append back or to flush the cut.
pub(crate) fn commit_round(
    root: &Path,
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    record: RoundRecord,
    write_guard: &WriteGuard,
) -> Result<Outcome, Reason> {
    let started = std::time::Instant::now();
    let prev = journal::read_chain_tip(root).map_err(|error| error.reason)?;
    let state_rev_before = world.state_rev;
    world.bump_state_rev()?;
    let save_bytes = save::emit(world)?.into_bytes();
    let line = build_round_line(record, state_rev_before, world, &save_bytes, &prev);
    let due = is_checkpoint_due(defs.checkpoint_every, world.round_index);
    let (payload, chain) = if due {
        let (payload, chain) = commit_checkpoint(line, world, &save_bytes)?;
        (payload, Some(chain))
    } else {
        (line, None)
    };
    let mut journal_path = append_to_bundle(root, &payload, write_guard)?;
    if let Some(chain) = chain {
        let end_result = end_checkpoint(root, world, &save_bytes, &chain, write_guard);
        if warn_if_left_open(end_result) && !journal_path.ends_with(".gz") {
            journal_path.push_str(".gz");
        }
    }
    tracing::info!(
        round_index = world.round_index,
        world_time = world.world_time,
        state_rev = world.state_rev,
        checkpoint_committed = due,
        elapsed_ms = started.elapsed().as_millis(),
        "round committed"
    );
    Ok(Outcome {
        state_rev: world.state_rev,
        journal_path,
        round_index: world.round_index,
        world_time: world.world_time,
    })
}

/// Commit a migrate record for `world`, which is already the journal tip or the on-disk save.
/// `restarts_replay` means `world` is a hand edit of the latest checkpoint, or the starting save
/// spawned again. The journal does not hold that change, so a checkpoint of the migrated save
/// follows the record and replay restarts from it. Its snapshot is on disk before the record, so a
/// crash after the append still replays. The caller holds the pack lock.
pub(crate) fn commit_migrate(
    root: &Path,
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    restarts_replay: bool,
    pack_guard: &PackGuard,
) -> Result<(), Reason> {
    let mut record = save::migration::build_record(defs, world, loader::hash(root)?)?;
    record.restarts_replay = restarts_replay;
    save::migration::run(world, &record)?;
    let has_round = journal::has_round(root, world.round_index).map_err(|error| error.reason)?;
    save::check::run(defs, world, has_round)
        .map_err(|diagnostics| diagnostic::find_reason(&diagnostics))?;
    let save_bytes = save::emit(world)?.into_bytes();
    record.state_hash = compute_blake2s_tagged(&save_bytes);
    let entry = records::Record::Migrate(record);
    let write_guard = lock::take_write(root, pack_guard)?;
    let prev = journal::read_chain_tip(root).map_err(|error| error.reason)?;
    let line = journal::commit(&entry, &prev);
    if restarts_replay {
        write_atomic(
            &journal::build_checkpoint_path(root, world.state_rev),
            &save_bytes,
        )?;
        let (payload, chain) = commit_checkpoint(line, world, &save_bytes)?;
        append_to_bundle(root, &payload, &write_guard)?;
        store_checkpoint(
            root,
            &save_bytes,
            world.state_rev,
            world.round_index,
            &chain,
            &write_guard,
        )?;
        warn_if_left_open(close_checkpointed(root, &write_guard));
    } else {
        append_to_bundle(root, &line, &write_guard)?;
    }
    tracing::info!(
        pack_rev = world.pack_rev.as_str(),
        state_rev = world.state_rev,
        restarts_replay,
        "pack migrated"
    );
    Ok(())
}

/// Follow a committed `line` with a checkpoint of `world`. Returns both lines and the
/// checkpoint's chain.
fn commit_checkpoint(
    line: String,
    world: &ecs::World<Save>,
    save_bytes: &[u8],
) -> Result<(String, String), Reason> {
    let prev = journal::read_chain(&line).map_err(|error| error.reason)?;
    let checkpoint = journal::build_checkpoint(
        world.round_index,
        world.state_rev,
        &compute_blake2s_tagged(save_bytes),
    );
    let committed = journal::commit(&checkpoint, &prev);
    let chain = journal::read_chain(&committed).map_err(|error| error.reason)?;
    Ok((format!("{line}{committed}"), chain))
}

fn build_round_line(
    mut record: RoundRecord,
    state_rev_before: u64,
    world: &ecs::World<Save>,
    save_bytes: &[u8],
    prev: &str,
) -> String {
    record.state_rev_before = state_rev_before;
    record.state_rev_after = world.state_rev;
    record.memories = world.list_memories().cloned().collect();
    record.state_hash = compute_blake2s_tagged(save_bytes);
    journal::commit(&records::Record::Round(record), prev)
}

fn is_checkpoint_due(every: u64, round_index: u64) -> bool {
    every > 0 && round_index > 0 && round_index.is_multiple_of(every)
}

fn append_to_bundle(
    root: &Path,
    payload: &str,
    write_guard: &WriteGuard,
) -> Result<String, Reason> {
    warn_if_left_open(close_checkpointed(root, write_guard));
    let path = journal::build_next_bundle_path(root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(refuse_io)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .map_err(refuse_io)?;
    let len_before_bytes = file.seek(SeekFrom::End(0)).map_err(refuse_io)?;
    let append_result = file
        .write_all(payload.as_bytes())
        .map_err(refuse_io)
        .and_then(|()| fsync_open_file(&file, &path))
        .and_then(|()| match path.parent() {
            Some(parent) if len_before_bytes == 0 => fsync_dir(parent),
            _ => Ok(()),
        });
    if let Err(reason) = append_result {
        file.set_len(len_before_bytes).map_err(refuse_io)?;
        fsync_open_file(&file, &path)?;
        return Err(reason);
    }
    Ok(path
        .strip_prefix(root)
        .unwrap_or(&path)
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
    let Some(bundle_path) = journal::find_live_bundle(root) else {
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
        let live = crate::store::journal::read_live_records(&root).unwrap();
        let round_rev = live.iter().rev().find_map(|entry| match entry {
            crate::store::records::Record::Round(record) => Some(record.state_rev_after),
            _ => None,
        });
        let checkpoint = crate::store::journal::find_latest_checkpoint(&live).unwrap();
        assert_eq!(session.world().state_rev, round_rev.unwrap());
        assert_eq!(session.world().state_rev, checkpoint.state_rev);
        assert!(root.join("state/journal/bundle-0000.jsonl").is_file());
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
        assert!(!root.join("state/journal/bundle-0000.jsonl").exists());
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
        let live = crate::store::journal::read_live_records(&root).unwrap();
        let checkpoint = crate::store::journal::find_latest_checkpoint(&live).unwrap();
        assert_eq!(session.world().state_rev, checkpoint.state_rev);

        play_round(&mut session, 3);
        let bundles = crate::store::journal::read_bundle_records(&root).unwrap();
        assert_eq!(bundles.len(), 2, "{bundles:?}");
        let (first_bundle, first_entries) = &bundles[0];
        let (second_bundle, second_entries) = &bundles[1];
        assert_eq!(count_checkpoints(first_entries), 1, "{first_bundle}");
        assert_eq!(count_checkpoints(second_entries), 0, "{second_bundle}");
        assert!(second_entries.iter().any(|entry| {
            matches!(entry, crate::store::records::Record::Round(record) if record.round_index == 3)
        }));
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
        let bundle_text = fs::read_to_string(&bundle_path).unwrap();

        durability::injected_fault::arm(".jsonl");
        let played = session.play(&crate::Presence::default(), "");
        assert_eq!(played.err(), Some(crate::Reason::StoreIo));
        assert_eq!(session.world().state_rev, state_rev);
        assert_eq!(fs::read_to_string(&bundle_path).unwrap(), bundle_text);

        play_round(&mut session, 2);
        drop(session);
        let resumed = crate::testing::resume(&root);
        assert_eq!(resumed.world().round_index, 2);
        drop(resumed);
        crate::round::verification::run(&root, None).unwrap();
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
