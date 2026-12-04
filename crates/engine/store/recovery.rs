//! Cut a torn journal line, complete a checkpoint a crash left half done, and remove stray temp files.

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};

use crate::store;
use crate::store::durability::{add_suffix, fsync_dir, fsync_file, refuse_io, rename};
use crate::store::journal;
use crate::store::journal::line;
use crate::store::lock_guard::WriteGuard;
use crate::store::save;
use crate::Reason;

/// Run by `lock::take` before the writer reads a pack that a crash may have left mid-commit.
pub(crate) fn recover(root: &Path, write_guard: &WriteGuard) -> Result<(), Reason> {
    let state_dir = root.join("state");
    cut_torn_end(root)?;
    close_checkpointed(root, write_guard)?;
    remove_tmp_files(&state_dir);
    Ok(())
}

/// Close every open bundle that ends in a checkpoint the save has: gzip its lines.
/// When the gzip is already complete, only the open bundle is removed. A bundle whose
/// checkpoint file is missing stays open, and the next commit writes that file and closes it.
pub(crate) fn close_checkpointed(root: &Path, _write_guard: &WriteGuard) -> Result<(), Reason> {
    let mut last_error = Ok(());
    for bundle_path in list_open_bundles(root) {
        let Some(checkpoint) = store::bundle::read_trailing_checkpoint(&bundle_path) else {
            continue;
        };
        if let Err(reason) = close_bundle(root, &bundle_path, &checkpoint) {
            last_error = Err(reason);
        }
    }
    last_error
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
        store::bundle::read_texts(&bundle_file, bundle_path).map_err(|error| error.reason)?;
    let bytes: Vec<u8> = (lines.into_iter())
        .flat_map(|(stored, _)| stored.into_bytes())
        .collect();
    let closed_path =
        bundle_path.with_file_name(bundle_file.replace(store::bundle::OPEN, store::bundle::CLOSED));
    if matches_closed_bundle(&closed_path, &bytes) {
        return remove_open_bundle(bundle_path);
    }
    let checkpoint_path = store::bundle::build_checkpoint_path(root, checkpoint.state_rev);
    let is_stored = |file_path: &Path| store::bundle::hashes_to(file_path, &checkpoint.state_hash);
    if !is_stored(&root.join(save::FILE)) || !is_stored(&checkpoint_path) {
        return Ok(());
    }
    let tmp_path = add_suffix(&closed_path, ".tmp");
    let gz_bytes = journal::compression::gzip_bytes(&bytes).map_err(refuse_io)?;
    fs::write(&tmp_path, gz_bytes).map_err(refuse_io)?;
    fsync_file(&tmp_path)?;
    rename(&tmp_path, &closed_path)?;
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
    let dir = root.join("state/journal");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut bundle_paths = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(file) = file.to_str() else {
            continue;
        };
        if file.ends_with(store::bundle::OPEN) && store::bundle::parse_index(file).is_some() {
            bundle_paths.push(entry.path());
        }
    }
    bundle_paths.sort();
    bundle_paths
}

fn cut_torn_end(root: &Path) -> Result<(), Reason> {
    let Some(bundle_path) = store::bundle::find_open(root) else {
        return Ok(());
    };
    let bundle_file = bundle_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let len = fs::metadata(&bundle_path).map_err(refuse_io)?.len() as usize;
    let Ok((_, end)) = store::bundle::read_open_texts(&bundle_file, &bundle_path) else {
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

fn remove_tmp_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let entry_path = entry.path();
        if entry_path.is_dir() {
            remove_tmp_files(&entry_path);
        } else if entry_path
            .file_name()
            .and_then(|file| file.to_str())
            .is_some_and(|file| file.ends_with(".tmp"))
        {
            let _ = fs::remove_file(entry_path);
        }
    }
}
