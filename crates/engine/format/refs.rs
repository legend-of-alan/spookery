//! The two ref files kept beside the bundles, the latest checkpoint and the last verified line:
//! where each one lives and what it holds.

use serde::{Deserialize, Serialize};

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
