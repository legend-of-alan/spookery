//! The pack versions the journal ran under, so past rounds can be played again after the pack files
//! change. Each version is a manifest of its files, and each distinct file content is stored once.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::diagnostic;
use crate::game::pack_defs::PackDefs;
use crate::hash::compute_blake2s_short_hex;
use crate::loader::{self, pack_files};
use crate::storage::bundle;
use crate::storage::durability::{self, fsync_dir, refuse_io, write_atomic};
use crate::storage::journal::compression;
use crate::storage::journal::line;
use crate::storage::lock_guard::WriteGuard;
use crate::storage::save;
use crate::Reason;

const DIR: &str = "state/pack_versions";
const FILES_DIR: &str = "state/pack_versions/files";
const MANIFEST_FILE: &str = "manifest.json";

/// Each file of a pack version, by its path from the pack root joined by `/`, and the 16-hex
/// Blake2s of its content.
type Manifest = BTreeMap<String, String>;

/// Store the files of the pack at `root` as the version `pack_rev`, unless `read` gives it already
/// or the files no longer hash to it. Its manifest goes last, so a crash leaves the version whole or
/// not stored. A failure is logged and stops nothing.
pub(crate) fn store(root: &Path, pack_rev: &str, _write_guard: &WriteGuard) {
    if let Err(code) = try_store(root, pack_rev) {
        tracing::warn!(code = %code, pack_rev, "the pack version is not stored");
    }
}

fn try_store(root: &Path, pack_rev: &str) -> Result<(), Reason> {
    if read(root, pack_rev).is_some() {
        return Ok(());
    }
    let files = pack_files::read_all(root)?;
    if loader::hash_files(&files) != pack_rev {
        return Ok(());
    }
    let mut manifest = Manifest::new();
    for (file, bytes) in files {
        let content_hash = compute_blake2s_short_hex(&bytes);
        if read_content(root, &content_hash).is_none() {
            let gz_bytes = compression::gzip_bytes(&bytes).map_err(refuse_io)?;
            write_atomic(&build_content_path(root, &content_hash), &gz_bytes)?;
        }
        manifest.insert(file, content_hash);
    }
    let json = serde_json::to_vec(&manifest).map_err(|_| Reason::Schema)?;
    write_atomic(&build_manifest_path(root, pack_rev), &json)
}

/// The files of the version `pack_rev`, each as its path from the pack root joined by `/` and its
/// bytes. `None` when it is not stored: its manifest or a file is missing, or they do not hash to
/// `pack_rev`.
pub(crate) fn read(root: &Path, pack_rev: &str) -> Option<Vec<(String, Vec<u8>)>> {
    let json = fs::read(build_manifest_path(root, pack_rev)).ok()?;
    let manifest: Manifest = serde_json::from_slice(&json).ok()?;
    let files = (manifest.into_iter())
        .map(|(file, content_hash)| Some((file, read_content(root, &content_hash)?)))
        .collect::<Option<Vec<_>>>()?;
    (loader::hash_files(&files) == pack_rev).then_some(files)
}

/// The defs a pack of `files` loads to, each file as `read` gives it. They are written to a
/// temporary directory, which is removed after. `None` when they do not load, and `Err` when they
/// cannot be written.
pub(crate) fn load_defs(files: &[(String, Vec<u8>)]) -> Result<Option<PackDefs>, Reason> {
    let temp_dir = std::env::temp_dir().join(format!("spook-pack-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&temp_dir).map_err(refuse_io)?;
    let defs = write_files(&temp_dir, files).map(|()| loader::run(&temp_dir).ok());
    if let Err(error) = fs::remove_dir_all(&temp_dir) {
        tracing::warn!(%error, temp_dir = %temp_dir.display(), "a temporary pack directory is left");
    }
    defs
}

/// Remove each stored version that neither the base's `pack_rev` nor a line past the base names,
/// then each stored file no version left lists. A failure is logged and stops nothing, and the next
/// call removes what is left.
pub(crate) fn remove_unused(root: &Path, _write_guard: &WriteGuard) {
    if let Err(code) = try_remove_unused(root) {
        tracing::warn!(code = %code, "unused pack versions stay until the next trim");
    }
}

fn try_remove_unused(root: &Path) -> Result<(), Reason> {
    let versions_dir = root.join(DIR);
    let kept_manifest_paths = list_kept_manifest_paths(root)?;
    let mut kept_hashes = BTreeSet::new();
    let files_dir = root.join(FILES_DIR);
    let mut version_dirs = list_entries(&versions_dir)?;
    version_dirs.retain(|entry_path| entry_path.is_dir() && *entry_path != files_dir);
    for version_dir in version_dirs {
        let manifest_path = version_dir.join(MANIFEST_FILE);
        if kept_manifest_paths.contains(&manifest_path) {
            let json = match fs::read(&manifest_path) {
                Ok(json) => json,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(refuse_io(error)),
            };
            let manifest: Manifest = serde_json::from_slice(&json).unwrap_or_default();
            kept_hashes.extend(manifest.into_values());
            continue;
        }
        if manifest_path.is_file() {
            durability::remove_file(&manifest_path)?;
            fsync_dir(&version_dir)?;
        }
        fs::remove_dir_all(&version_dir).map_err(refuse_io)?;
    }
    let kept_content_paths: BTreeSet<PathBuf> = (kept_hashes.iter())
        .map(|content_hash| build_content_path(root, content_hash))
        .collect();
    for content_path in list_entries(&files_dir)? {
        if !kept_content_paths.contains(&content_path) {
            durability::remove_file(&content_path)?;
        }
    }
    Ok(())
}

/// The manifest path of each `pack_rev` the base or a line past it names.
fn list_kept_manifest_paths(root: &Path) -> Result<BTreeSet<PathBuf>, Reason> {
    let base = save::parse_bytes(&bundle::read_base(root)?)
        .map_err(|diagnostics| diagnostic::find_reason(&diagnostics))?;
    let lines = bundle::read_lines(root).map_err(|error| error.reason)?;
    let line_pack_revs = lines.iter().filter_map(|line| match line {
        line::Line::Change(change) if change.state_rev_after > base.state_rev => {
            change.get_pack_rev()
        }
        line::Line::Change(_) | line::Line::Checkpoint(_) => None,
    });
    Ok(std::iter::once(base.pack_rev.as_str())
        .chain(line_pack_revs)
        .map(|pack_rev| build_manifest_path(root, pack_rev))
        .collect())
}

/// The path of each entry of `dir`, or none when there is no `dir`.
fn list_entries(dir: &Path) -> Result<Vec<PathBuf>, Reason> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(dir).map_err(refuse_io)?;
    entries
        .map(|entry| entry.map(|entry| entry.path()).map_err(refuse_io))
        .collect()
}

/// The stored content that hashes to `content_hash`. `None` when it is missing or damaged.
fn read_content(root: &Path, content_hash: &str) -> Option<Vec<u8>> {
    let gz_bytes = fs::read(build_content_path(root, content_hash)).ok()?;
    let bytes = compression::gunzip_bytes(&gz_bytes).ok()?;
    (compute_blake2s_short_hex(&bytes) == content_hash).then_some(bytes)
}

/// Write `files` under `dir`. An empty path or one that would leave `dir` is refused with `SCHEMA`.
fn write_files(dir: &Path, files: &[(String, Vec<u8>)]) -> Result<(), Reason> {
    for (file, bytes) in files {
        let is_inside = |component| matches!(component, Component::Normal(_));
        if file.is_empty() || !Path::new(file).components().all(is_inside) {
            return Err(Reason::Schema);
        }
        let file_path = dir.join(file);
        if let Some(parent) = file_path.parent() {
            fs::create_dir_all(parent).map_err(refuse_io)?;
        }
        fs::write(&file_path, bytes).map_err(refuse_io)?;
    }
    Ok(())
}

/// The manifest of the version `pack_rev`, in a folder named by its hex, without its `blake2s:`.
fn build_manifest_path(root: &Path, pack_rev: &str) -> PathBuf {
    let pack_rev_hex = pack_rev.strip_prefix("blake2s:").unwrap_or(pack_rev);
    root.join(DIR).join(pack_rev_hex).join(MANIFEST_FILE)
}

fn build_content_path(root: &Path, content_hash: &str) -> PathBuf {
    root.join(FILES_DIR).join(format!("{content_hash}.gz"))
}
