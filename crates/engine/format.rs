//! The save and journal format: the save's text, journal records, lines, rows and bundles, the
//! two ref files beside the bundles, the rules version saves and bundles carry, and the error a
//! journal file is refused with. It does no I/O.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Reason;

pub(crate) mod bundle;
pub(crate) mod line;
pub(crate) mod records;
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

/// The ref file that names the latest checkpoint.
pub(crate) const LATEST_CHECKPOINT_REF_FILE: &str = "state/journal/latest_checkpoint_ref.json";
/// The ref file that holds the last line a verification passed.
pub(crate) const VERIFIED_REF_FILE: &str = "state/journal/verified_ref.json";

/// The latest checkpoint's `state_rev`, hash and chain, written beside the bundles so startup
/// can skip them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LatestCheckpointRef {
    /// A file whose `rules_rev` is not `RULES_REV` is refused as `RULES_REV_MISMATCH`.
    pub(crate) rules_rev: u64,
    pub(crate) state_rev: u64,
    pub(crate) round_index: u64,
    pub(crate) state_hash: String,
    pub(crate) chain: String,
}

/// The last line a verification passed: its round, its `state_rev`, the `pack_rev` its rounds ran
/// under, and its chain hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifiedRef {
    pub(crate) round_index: u64,
    pub(crate) state_rev: u64,
    pub(crate) pack_rev: String,
    pub(crate) chain: String,
}
