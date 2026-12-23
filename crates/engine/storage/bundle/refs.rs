//! Reads the two ref files beside the bundles, the latest checkpoint and the last verified line.

use std::fs;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::hash::compute_blake2s_tagged;
use crate::storage::durability::refuse_io;
use crate::storage::journal;
use crate::storage::save;
use crate::Reason;

pub(crate) fn read_latest_checkpoint(
    pack: &Path,
) -> Result<Option<journal::refs::LatestCheckpoint>, journal::Error> {
    let ref_file = journal::refs::LATEST_CHECKPOINT_FILE;
    let latest_checkpoint_ref: Option<journal::refs::LatestCheckpoint> =
        read_json(pack, ref_file, "the latest checkpoint could not be read")?;
    if let Some(latest_checkpoint_ref) = &latest_checkpoint_ref {
        save::check_rules_rev(latest_checkpoint_ref.rules_rev).map_err(|reason| {
            journal::Error::new(&pack.join(ref_file), reason, "written by older rules")
        })?;
    }
    Ok(latest_checkpoint_ref)
}

/// The last line a verification passed, or `None` when none has.
pub(crate) fn read_verified(
    pack: &Path,
) -> Result<Option<journal::refs::VerifiedRef>, journal::Error> {
    read_json(
        pack,
        journal::refs::VERIFIED_FILE,
        "the verified ref could not be read",
    )
}

/// `true` when a save at `state_rev` claims the latest checkpoint's `state_rev` but not its
/// `bytes`. A save from before that checkpoint is one that did not land, not an edit.
pub(crate) fn is_edit_of_latest_checkpoint(
    pack: &Path,
    state_rev: u64,
    bytes: &[u8],
) -> Result<bool, journal::Error> {
    Ok(
        read_latest_checkpoint(pack)?.is_some_and(|latest_checkpoint_ref| {
            latest_checkpoint_ref.state_rev == state_rev
                && latest_checkpoint_ref.state_hash != compute_blake2s_tagged(bytes)
        }),
    )
}

/// What `ref_file` under `pack` holds, or `None` when it is not there. A file that cannot be read
/// is an error whose detail is `unreadable_detail`.
fn read_json<T: DeserializeOwned>(
    pack: &Path,
    ref_file: &str,
    unreadable_detail: &str,
) -> Result<Option<T>, journal::Error> {
    let ref_path = pack.join(ref_file);
    if !ref_path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&ref_path)
        .map_err(|error| journal::Error::new(&ref_path, refuse_io(error), unreadable_detail))?;
    let mut de = serde_json::Deserializer::from_str(text.trim_end());
    let contents = serde_path_to_error::deserialize(&mut de).map_err(|err| {
        journal::Error::new(
            Path::new(ref_file),
            Reason::JournalDiverged,
            &err.to_string(),
        )
    })?;
    Ok(Some(contents))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latest_checkpoint_ref_from_other_rules_is_refused() {
        let pack = crate::testing::copy_pack("docks", "other-rules-checkpoint-ref");
        let ref_path = pack.join(journal::refs::LATEST_CHECKPOINT_FILE);
        fs::create_dir_all(ref_path.parent().unwrap()).unwrap();
        let older = journal::refs::LatestCheckpoint {
            rules_rev: save::RULES_REV - 1,
            state_rev: 1,
            round_index: 1,
            state_hash: String::new(),
        };
        fs::write(&ref_path, serde_json::to_string(&older).unwrap()).unwrap();
        let refused = read_latest_checkpoint(&pack).unwrap_err();
        assert_eq!(refused.reason, Reason::RulesRevMismatch);
        let _ = fs::remove_dir_all(&pack);
    }
}
