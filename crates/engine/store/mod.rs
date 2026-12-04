//! Save, journal, session tape, pack lock, and the rules version saves and bundles carry.

use crate::Reason;

pub(crate) mod bundle;
pub(crate) mod durability;
pub(crate) mod journal;
pub(crate) mod line;
pub mod lock;
pub(crate) mod records;
pub(crate) mod recovery;
pub(crate) mod rows;
pub(crate) mod save;
pub(crate) mod save_file;
pub mod tape;
mod writer;

pub use lock::PackGuard;
pub(crate) use writer::{
    commit_migrate, commit_pending, commit_round, write_latest_checkpoint, write_verified_ref,
    Outcome,
};

/// Rules version every save carries and every journal bundle starts with.
/// A different version is refused.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub const RULES_REV: u64 = 39;

pub(crate) fn check_rules_rev(rev: u64) -> Result<(), Reason> {
    if rev == RULES_REV {
        Ok(())
    } else {
        Err(Reason::RulesRevMismatch)
    }
}
