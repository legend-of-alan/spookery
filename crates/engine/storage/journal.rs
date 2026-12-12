//! The journal's types: its lines, how a bundle stores a line, the bytes of a bundle, the two refs
//! beside the bundles, the error a journal file is refused with, and what a verification did not
//! play the same way again.
//! It does no I/O. `storage::bundle` reads the files, and `storage::writer` and `storage::recovery`
//! write them.

use std::path::Path;

use crate::Reason;

pub(crate) mod compression;
pub(crate) mod divergence;
pub(crate) mod encoding;
pub(crate) mod line;
pub(crate) mod refs;

/// A journal file that could not be read or breaks the format: the file, what is wrong with it,
/// and the reason it is refused with.
#[derive(Debug)]
pub struct Error {
    pub file_path: String,
    pub detail: String,
    pub reason: Reason,
}

impl Error {
    pub(crate) fn new(file_path: &Path, reason: Reason, detail: &str) -> Self {
        Self {
            file_path: file_path.to_string_lossy().replace('\\', "/"),
            detail: detail.to_string(),
            reason,
        }
    }
}
