//! Cut a torn journal line, complete a checkpoint a crash left half done, remove stray temp files,
//! and put a lost `save.yaml` back from the journal.

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};

use crate::game::Save;
use crate::hash::compute_blake2s_tagged;
use crate::storage;
use crate::storage::durability::{add_suffix, fsync_dir, fsync_file, refuse_io, rename};
use crate::storage::journal;
use crate::storage::journal::divergence;
use crate::storage::journal::line;
use crate::storage::lock_guard::WriteGuard;
use crate::storage::save;
use crate::storage::save::diff;
use crate::Reason;

/// Run by `lock::take` before the writer reads a pack that a crash may have left mid-commit.
pub(crate) fn run(root: &Path, write_guard: &WriteGuard) -> Result<(), Reason> {
    let state_dir = root.join("state");
    cut_torn_end(root)?;
    close_checkpointed(root, write_guard)?;
    remove_temp_files(&state_dir);
    if let Some(bytes) = rebuild_lost_save(root)? {
        save::file::write(root, &bytes)?;
    }
    Ok(())
}

/// Close every open bundle that ends in a checkpoint the save has: gzip its lines.
/// When the gzip is already complete, only the open bundle is removed. A bundle whose
/// checkpoint file is missing stays open, and the next commit writes that file and closes it.
pub(crate) fn close_checkpointed(root: &Path, _write_guard: &WriteGuard) -> Result<(), Reason> {
    let mut result = Ok(());
    for bundle_path in list_open_bundles(root) {
        let Some(checkpoint) = storage::bundle::read_trailing_checkpoint(&bundle_path) else {
            continue;
        };
        if let Err(reason) = close_bundle(root, &bundle_path, &checkpoint) {
            result = Err(reason);
        }
    }
    result
}

/// Close `bundle_path`, which ends in `checkpoint`, once the save and the checkpoint file both hold
/// the save it stamps.
fn close_bundle(
    root: &Path,
    bundle_path: &Path,
    checkpoint: &line::Checkpoint,
) -> Result<(), Reason> {
    let bundle_file = bundle_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let lines =
        storage::bundle::read_texts(&bundle_file, bundle_path).map_err(|error| error.reason)?;
    let bytes: Vec<u8> = (lines.into_iter())
        .flat_map(|(stored, _)| stored.into_bytes())
        .collect();
    let closed_path = bundle_path
        .with_file_name(bundle_file.replace(storage::bundle::OPEN, storage::bundle::CLOSED));
    if matches_closed_bundle(&closed_path, &bytes) {
        return remove_open_bundle(bundle_path);
    }
    let checkpoint_path = storage::bundle::build_checkpoint_path(root, checkpoint.state_rev);
    let is_stored =
        |file_path: &Path| storage::bundle::hashes_to(file_path, &checkpoint.state_hash);
    if !is_stored(&root.join(save::FILE)) || !is_stored(&checkpoint_path) {
        return Ok(());
    }
    let temp_path = add_suffix(&closed_path, ".tmp");
    let gz_bytes = journal::compression::gzip_bytes(&bytes).map_err(refuse_io)?;
    fs::write(&temp_path, gz_bytes).map_err(refuse_io)?;
    fsync_file(&temp_path)?;
    rename(&temp_path, &closed_path)?;
    remove_open_bundle(bundle_path)
}

fn matches_closed_bundle(closed_path: &Path, open_bytes: &[u8]) -> bool {
    if !closed_path.is_file() {
        return false;
    }
    let Ok(gz_bytes) = fs::read(closed_path) else {
        return false;
    };
    journal::compression::gunzip_bytes(&gz_bytes)
        .ok()
        .as_deref()
        == Some(open_bytes)
}

fn remove_open_bundle(bundle_path: &Path) -> Result<(), Reason> {
    fs::remove_file(bundle_path).map_err(refuse_io)?;
    if let Some(parent) = bundle_path.parent() {
        fsync_dir(parent)?;
    }
    Ok(())
}

fn list_open_bundles(root: &Path) -> Vec<PathBuf> {
    let dir = root.join(storage::bundle::JOURNAL_DIR);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut bundle_paths = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(file) = file.to_str() else {
            continue;
        };
        if file.ends_with(storage::bundle::OPEN) && storage::bundle::parse_index(file).is_some() {
            bundle_paths.push(entry.path());
        }
    }
    bundle_paths.sort();
    bundle_paths
}

fn cut_torn_end(root: &Path) -> Result<(), Reason> {
    let Some(bundle_path) = storage::bundle::find_open(root) else {
        return Ok(());
    };
    let bundle_file = bundle_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let len = fs::metadata(&bundle_path).map_err(refuse_io)?.len() as usize;
    let Ok((_, end)) = storage::bundle::read_open_texts(&bundle_file, &bundle_path) else {
        return Ok(());
    };
    if end == len {
        return Ok(());
    }
    let file = OpenOptions::new()
        .write(true)
        .open(&bundle_path)
        .map_err(refuse_io)?;
    file.set_len(end as u64).map_err(refuse_io)?;
    fsync_file(&bundle_path)?;
    tracing::warn!(
        bundle_path = %bundle_path.display(),
        cut_bytes = len - end,
        "cut a torn journal line a crash left"
    );
    Ok(())
}

fn remove_temp_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let entry_path = entry.path();
        if entry_path.is_dir() {
            remove_temp_files(&entry_path);
        } else if entry_path
            .file_name()
            .and_then(|file| file.to_str())
            .is_some_and(|file| file.ends_with(".tmp"))
        {
            let _ = fs::remove_file(entry_path);
        }
    }
}

/// The latest checkpoint's save, replayed from the journal, when `save.yaml` should hold it and
/// does not: it is missing or does not parse, a crash left it at another line, or migrate's hand
/// edit is in it with the migrate line already written. `None` when the journal has no checkpoint,
/// `save.yaml` hashes to it, or `save.yaml` is a hand edit, which stays.
pub(crate) fn rebuild_lost_save(root: &Path) -> Result<Option<Vec<u8>>, divergence::Error> {
    let Some(latest_checkpoint_ref) = storage::bundle::refs::read_latest_checkpoint(root)? else {
        return Ok(None);
    };
    match save::file::read_bytes(&root.join(save::FILE)) {
        Ok(bytes) => {
            if compute_blake2s_tagged(&bytes) == latest_checkpoint_ref.state_hash {
                return Ok(None);
            }
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if let Ok(file_save) = save::parse(text) {
                    let at_checkpoint = file_save.state_rev == latest_checkpoint_ref.state_rev;
                    let is_hand_edit = at_checkpoint
                        || save::emit(&file_save)
                            .map(|emitted| emitted.into_bytes())
                            .ok()
                            .as_deref()
                            != Some(bytes.as_slice());
                    let state_rev = latest_checkpoint_ref.state_rev;
                    if is_hand_edit
                        && !(at_checkpoint && is_left_by_migrate(root, text, state_rev)?)
                    {
                        return Ok(None);
                    }
                }
            }
        }
        Err(Reason::NotInSpec) => {}
        Err(reason) => return Err(reason.into()),
    }
    if !root.join("pack.yaml").is_file() {
        return Err(Reason::NotInSpec.into());
    }
    let lines = storage::bundle::read_lines(root)?;
    let base = storage::bundle::read_base(root)?;
    let report = line::apply_journal(&lines, &base, Some(latest_checkpoint_ref.state_rev))?;
    if compute_blake2s_tagged(&report.replayed_yaml) != latest_checkpoint_ref.state_hash {
        return Err(divergence::build_for_checkpoint(
            latest_checkpoint_ref.state_rev,
            latest_checkpoint_ref.round_index,
            "state hash differed",
        )
        .with_replayed_bytes(report.replayed_yaml)
        .into());
    }
    Ok(Some(report.replayed_yaml))
}

/// Whether `text`, a save at the checkpoint `state_rev` that differs from it, is a hand edit
/// that the migrate line after the checkpoint already holds: migrate wrote its line, then a crash
/// came before it put the checkpoint back. Putting that line's rows in gives the same save from
/// `text` as from the checkpoint.
fn is_left_by_migrate(root: &Path, text: &str, state_rev: u64) -> Result<bool, divergence::Error> {
    let lines = storage::bundle::read_lines(root)?;
    let migrate_line = lines.iter().find_map(|line| match line {
        line::Line::Change(change)
            if change.state_rev_before == state_rev && change.rounds.is_empty() =>
        {
            Some(change)
        }
        _ => None,
    });
    let Some(migrate_line) = migrate_line else {
        return Ok(false);
    };
    let Ok(bytes) =
        save::file::read_bytes(&storage::bundle::build_checkpoint_path(root, state_rev))
    else {
        return Ok(false);
    };
    let checkpoint = save::parse_bytes(&bytes)?;
    let put_in = |save: Save| {
        let save = diff::apply(save, &migrate_line.diff).ok()?;
        save::emit(&save).ok()
    };
    Ok(put_in(checkpoint).is_some_and(|from_checkpoint| {
        save::parse(text).ok().and_then(put_in) == Some(from_checkpoint)
    }))
}
