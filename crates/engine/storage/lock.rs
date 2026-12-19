//! Lock the pack for one writer, and keep readers out while it writes. The guards these return
//! are in `lock_guard`.

use std::fs::{File, OpenOptions};
use std::path::Path;

use crate::storage::lock_guard::{LockedFile, PackGuard, ReadGuard, WriteGuard};
use crate::storage::recovery;
use crate::Reason;

const PACK_LOCK_PATH: &str = "state/.pack.lock";
const RW_LOCK_PATH: &str = "state/.pack.rw.lock";

/// Take `state/.pack.lock`, then complete or roll back a commit a crash left half done, and put a
/// lost `save.yaml` back.
/// The lock makes this process the pack's writer, so only it repairs the pack.
/// A path with no `state/` is `NOT_IN_SPEC`. A second writer is refused with `COMMIT_CONFLICT`.
pub fn take(root: &Path) -> Result<PackGuard, Reason> {
    let file = open_file(root, PACK_LOCK_PATH)?;
    let pack_guard = PackGuard {
        _file: LockedFile::try_lock(file)?,
    };
    recovery::run(root, &take_write(root, &pack_guard)?)?;
    Ok(pack_guard)
}

/// Wait for readers to be done, then keep new ones out until the guard drops.
/// Only the pack's writer takes it, and never inside another write guard.
pub(crate) fn take_write(root: &Path, _pack_guard: &PackGuard) -> Result<WriteGuard, Reason> {
    Ok(WriteGuard {
        _file: LockedFile::lock(open_file(root, RW_LOCK_PATH)?)?,
    })
}

/// Wait out a write in progress, then hold the next one off until the guard drops.
/// An existing lock file opens read-only, so a reader needs no write access to `state/`.
pub(crate) fn take_read(root: &Path) -> Result<ReadGuard, Reason> {
    let file = match File::open(root.join(RW_LOCK_PATH)) {
        Ok(file) => file,
        Err(_) => open_file(root, RW_LOCK_PATH)?,
    };
    Ok(ReadGuard {
        _file: LockedFile::lock_shared(file, || {
            #[cfg(feature = "testing")]
            {
                let mut handlers = READ_WAIT_HANDLERS.lock().unwrap();
                if let Some(index) = handlers.iter().position(|(watched, _)| watched == root) {
                    let (_, handler) = handlers.swap_remove(index);
                    drop(handlers);
                    handler();
                }
            }
        })?,
    })
}

#[cfg(feature = "testing")]
type ReadWaitHandler = Box<dyn FnOnce() + Send>;

/// Handlers a test set with `set_read_wait_handler`, each with the pack root it watches.
#[cfg(feature = "testing")]
static READ_WAIT_HANDLERS: std::sync::Mutex<Vec<(std::path::PathBuf, ReadWaitHandler)>> =
    std::sync::Mutex::new(Vec::new());

/// Call `handler` once, the next time a read of `root` finds the write guard held,
/// just before it waits for the guard to drop.
#[cfg(feature = "testing")]
pub fn set_read_wait_handler(root: &Path, handler: impl FnOnce() + Send + 'static) {
    let mut handlers = READ_WAIT_HANDLERS.lock().unwrap();
    handlers.push((root.to_path_buf(), Box::new(handler)));
}

fn open_file(root: &Path, rel_path: &str) -> Result<File, Reason> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(rel_path))
        .map_err(|_| Reason::NotInSpec)
}
