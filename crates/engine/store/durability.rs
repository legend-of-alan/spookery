//! Flush a file or a directory, and rename into place.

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

/// `path` with `suffix` added to its file name, such as `save.yaml.tmp`.
pub(crate) fn add_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut file = path.file_name().unwrap_or_default().to_os_string();
    file.push(suffix);
    path.with_file_name(file)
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
    #[cfg_attr(not(test), expect(unused_variables))] path: &Path,
) -> Result<(), Reason> {
    #[cfg(test)]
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

pub(crate) fn rename(from: &Path, to: &Path) -> Result<(), Reason> {
    std::fs::rename(from, to).map_err(refuse_io)
}

/// Test-only. The next fsync of a path ending in the armed suffix returns a store IO error.
#[cfg(test)]
pub(crate) mod injected_fault {
    use std::cell::RefCell;
    use std::path::Path;

    thread_local! {
        static NEXT_WRITE: RefCell<Option<&'static str>> = const { RefCell::new(None) };
    }

    pub(crate) fn arm(suffix: &'static str) {
        NEXT_WRITE.with(|slot| *slot.borrow_mut() = Some(suffix));
    }

    pub(crate) fn clear() {
        NEXT_WRITE.with(|slot| *slot.borrow_mut() = None);
    }

    /// Clears the armed injected fault on drop.
    pub(crate) struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            clear();
        }
    }

    pub(crate) fn take(path: &Path) -> bool {
        NEXT_WRITE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let Some(suffix) = *slot else {
                return false;
            };
            let hit = path
                .file_name()
                .and_then(|file| file.to_str())
                .is_some_and(|file| file.ends_with(suffix));
            if hit {
                *slot = None;
            }
            hit
        })
    }
}
