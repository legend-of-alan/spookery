//! The save and journal format: the save's text, journal records, lines, rows, bundles and refs,
//! the rules version saves and bundles carry, and the error a journal file is refused with. It
//! does no I/O.

use std::path::Path;

use crate::Reason;

pub(crate) mod bundle;
pub(crate) mod line;
pub(crate) mod records;
pub(crate) mod refs;
pub(crate) mod rows;
pub(crate) mod save;

/// Rules version every save carries and every journal bundle starts with.
/// A different version is refused.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub const RULES_REV: u64 = 39;

pub(crate) fn check_rules_rev(rules_rev: u64) -> Result<(), Reason> {
    if rules_rev == RULES_REV {
        Ok(())
    } else {
        Err(Reason::RulesRevMismatch)
    }
}

/// A journal file that could not be read or breaks the format: the file, what is wrong with it,
/// and the reason it is refused with.
#[derive(Debug)]
pub struct JournalError {
    pub file_path: String,
    pub detail: String,
    pub reason: Reason,
}

impl JournalError {
    pub(crate) fn new(file_path: &Path, reason: Reason, detail: &str) -> Self {
        Self {
            file_path: file_path.to_string_lossy().replace('\\', "/"),
            detail: detail.to_string(),
            reason,
        }
    }
}
