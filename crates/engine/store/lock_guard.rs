//! The guards that `lock::take`, `take_write` and `take_read` return: the writer's `PackGuard`,
//! and the `WriteGuard` and `ReadGuard` over the read-write lock file.
//! `LockedFile` owns the OS file lock and releases it on drop, and it is what each guard holds.

use std::fs::{File, TryLockError};

use crate::Reason;

/// A locked file that unlocks on drop, even while a child process still holds a copy of the
/// handle.
/// The field is private to this file, so the only way to build one is a
/// constructor below that takes the lock first.
pub(super) struct LockedFile(File);

impl LockedFile {
    /// Lock without waiting. A lock held elsewhere is `COMMIT_CONFLICT`.
    pub(super) fn try_lock(file: File) -> Result<Self, Reason> {
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(TryLockError::WouldBlock) => Err(Reason::CommitConflict),
            Err(TryLockError::Error(_)) => Err(Reason::StoreIo),
        }
    }

    /// Wait for the exclusive lock.
    pub(super) fn lock(file: File) -> Result<Self, Reason> {
        file.lock().map_err(|_| Reason::NotInSpec)?;
        Ok(Self(file))
    }

    /// Take a shared lock, calling `wait_handler` first when a writer holds the file.
    pub(super) fn lock_shared(file: File, wait_handler: impl FnOnce()) -> Result<Self, Reason> {
        match file.try_lock_shared() {
            Ok(()) => return Ok(Self(file)),
            Err(TryLockError::WouldBlock) => wait_handler(),
            Err(TryLockError::Error(_)) => return Err(Reason::NotInSpec),
        }
        file.lock_shared().map_err(|_| Reason::NotInSpec)?;
        Ok(Self(file))
    }

    #[cfg(feature = "testing")]
    pub(super) fn file(&self) -> &File {
        &self.0
    }
}

impl Drop for LockedFile {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Held for as long as a process has the pack open for writing.
/// Dropping it unlocks the file, which releases the lock.
pub struct PackGuard {
    // repeats module: std guard naming (MutexGuard, RwLockWriteGuard)
    pub(super) _file: LockedFile,
}

#[cfg(feature = "testing")]
impl PackGuard {
    pub(crate) fn file(&self) -> &File {
        self._file.file()
    }
}

/// Held while the writer writes, so no reader sees a write halfway done.
/// The inner write helpers take `&WriteGuard`, so a write without one does not compile.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub struct WriteGuard {
    // repeats module: std guard naming (MutexGuard, RwLockWriteGuard)
    pub(super) _file: LockedFile,
}

/// Held while a reader builds a session from the files on disk.
pub(crate) struct ReadGuard {
    // repeats module: std guard naming (MutexGuard, RwLockWriteGuard)
    pub(super) _file: LockedFile,
}
