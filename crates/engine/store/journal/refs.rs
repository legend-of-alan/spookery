//! Reads the two ref files beside the bundles, the latest checkpoint and the last verified line.

use std::fs;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::format;
use crate::hash::compute_blake2s_tagged;
use crate::Reason;

pub(crate) fn read_latest_checkpoint_ref(
    pack: &Path,
) -> Result<Option<format::refs::LatestCheckpointRef>, format::JournalError> {
    let path = pack.join(format::refs::LATEST_CHECKPOINT_REF_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|_| {
        format::JournalError::new(
            &path,
            Reason::StoreIo,
            "the latest checkpoint could not be read",
        )
    })?;
    let latest_checkpoint_ref: format::refs::LatestCheckpointRef =
        parse_json(format::refs::LATEST_CHECKPOINT_REF_FILE, &text)?;
    if let Err(reason) = format::check_rules_rev(latest_checkpoint_ref.rules_rev) {
        return Err(format::JournalError::new(
            &path,
            reason,
            "written by older rules",
        ));
    }
    Ok(Some(latest_checkpoint_ref))
}

/// The last line a verification passed, or `None` when none has.
pub(crate) fn read_verified_ref(
    pack: &Path,
) -> Result<Option<format::refs::VerifiedRef>, format::JournalError> {
    let path = pack.join(format::refs::VERIFIED_REF_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|_| {
        format::JournalError::new(&path, Reason::StoreIo, "the verified ref could not be read")
    })?;
    Ok(Some(parse_json(format::refs::VERIFIED_REF_FILE, &text)?))
}

/// `true` when a save at `state_rev` claims the latest checkpoint's `state_rev` but not its
/// `bytes`. A save from before that checkpoint is one that did not land, not an edit.
pub(crate) fn is_edit_of_latest_checkpoint(
    pack: &Path,
    state_rev: u64,
    bytes: &[u8],
) -> Result<bool, format::JournalError> {
    Ok(
        read_latest_checkpoint_ref(pack)?.is_some_and(|latest_checkpoint_ref| {
            latest_checkpoint_ref.state_rev == state_rev
                && latest_checkpoint_ref.state_hash != compute_blake2s_tagged(bytes)
        }),
    )
}

fn parse_json<T: DeserializeOwned>(ref_file: &str, text: &str) -> Result<T, format::JournalError> {
    let mut de = serde_json::Deserializer::from_str(text.trim_end());
    serde_path_to_error::deserialize(&mut de).map_err(|err| {
        format::JournalError::new(
            Path::new(ref_file),
            Reason::JournalDiverged,
            &err.to_string(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latest_checkpoint_ref_from_other_rules_is_refused() {
        let pack = crate::testing::copy_pack("docks", "other-rules-checkpoint-ref");
        let path = pack.join(format::refs::LATEST_CHECKPOINT_REF_FILE);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let older = format::refs::LatestCheckpointRef {
            rules_rev: format::RULES_REV - 1,
            state_rev: 1,
            round_index: 1,
            state_hash: String::new(),
            chain: String::new(),
        };
        fs::write(&path, serde_json::to_string(&older).unwrap()).unwrap();
        let refused = read_latest_checkpoint_ref(&pack).unwrap_err();
        assert_eq!(refused.reason, Reason::RulesRevMismatch);
        let _ = fs::remove_dir_all(&pack);
    }
}
