//! Flush a file or a directory, rename into place, and remove a file.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::Reason;

/// Refuse a filesystem failure in the store. The disk refused, so a resend will not help.
pub(crate) fn refuse_io(error: std::io::Error) -> Reason {
    tracing::debug!(%error, "the disk refused a store read or write");
    Reason::StoreIo
}

/// Write `bytes` to a temp file, flush it, and rename it over `target_path`.
pub(crate) fn write_atomic(target_path: &Path, bytes: &[u8]) -> Result<(), Reason> {
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent).map_err(refuse_io)?;
    }
    let temp_path = add_suffix(target_path, ".tmp");
    {
        let mut file = File::create(&temp_path).map_err(refuse_io)?;
        file.write_all(bytes).map_err(refuse_io)?;
    }
    fsync_file(&temp_path)?;
    rename(&temp_path, target_path)?;
    if let Some(parent) = target_path.parent() {
        fsync_dir(parent)?;
    }
    Ok(())
}

/// `file_path` with `suffix` added to its file name, such as `save.yaml.tmp`.
fn add_suffix(file_path: &Path, suffix: &str) -> PathBuf {
    let mut file_name = file_path.file_name().unwrap_or_default().to_os_string();
    file_name.push(suffix);
    file_path.with_file_name(file_name)
}

pub(crate) fn fsync_file(path: &Path) -> Result<(), Reason> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(refuse_io)?;
    fsync_open_file(&file, path)
}

/// Flush the already open `file` to disk without reopening it. `path` names it for an injected
/// fault.
pub(crate) fn fsync_open_file(
    file: &File,
    #[cfg_attr(not(feature = "testing"), expect(unused_variables))] path: &Path,
) -> Result<(), Reason> {
    #[cfg(feature = "testing")]
    if injected_fault::take(path) {
        return Err(Reason::StoreIo);
    }
    file.sync_all().map_err(refuse_io)
}

pub(crate) fn fsync_dir(path: &Path) -> Result<(), Reason> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
            .map_err(refuse_io)?;
        file.sync_all().map_err(refuse_io)?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let file = std::fs::File::open(path).map_err(refuse_io)?;
        file.sync_all().map_err(refuse_io)?;
        Ok(())
    }
}

fn rename(from: &Path, to: &Path) -> Result<(), Reason> {
    std::fs::rename(from, to).map_err(refuse_io)
}

/// Remove the file at `path`. The caller flushes its directory.
pub(crate) fn remove_file(path: &Path) -> Result<(), Reason> {
    #[cfg(feature = "testing")]
    if injected_fault::take(path) {
        return Err(Reason::StoreIo);
    }
    fs::remove_file(path).map_err(refuse_io)
}

/// Test-only. The next fsync or removal of a path given to `fail_next` returns a store IO error,
/// once. Unfired paths are shared by every thread.
#[cfg(feature = "testing")]
pub(crate) mod injected_fault {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static UNFIRED_PATHS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    /// Fail the next fsync or removal of the file at `path`, and only that one.
    pub fn fail_next(path: &Path) {
        UNFIRED_PATHS.lock().unwrap().push(path.to_path_buf());
    }

    /// Whether the fault injected for `path` has failed an fsync or removal. True for a path with
    /// no injected fault.
    pub fn has_fired(path: &Path) -> bool {
        !UNFIRED_PATHS
            .lock()
            .unwrap()
            .iter()
            .any(|unfired_path| unfired_path == path)
    }

    pub(crate) fn take(path: &Path) -> bool {
        let mut unfired_paths = UNFIRED_PATHS.lock().unwrap();
        let index = unfired_paths
            .iter()
            .position(|unfired_path| unfired_path == path);
        index
            .map(|index| unfired_paths.swap_remove(index))
            .is_some()
    }
}
