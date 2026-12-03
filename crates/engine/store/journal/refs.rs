//! The two refs kept beside the bundles: the latest checkpoint and the last verified line.

use std::fs;
use std::path::Path;

use serde::de::DeserializeOwned;

use super::Error;
use crate::hash::compute_blake2s_tagged;
use crate::store;
use crate::store::records;
use crate::Reason;

pub(crate) const LATEST_CHECKPOINT_REF: &str = "state/journal/latest_checkpoint_ref.json";
pub(crate) const VERIFIED_REF: &str = "state/journal/verified_ref.json";

/// The latest checkpoint, written beside the bundles so startup can skip them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct LatestCheckpointRef {
    /// A file whose `rules_rev` is missing or not `RULES_REV` is refused as `RULES_REV_MISMATCH`.
    pub rules_rev: u64,
    pub state_rev: u64,
    pub round_index: u64,
    pub state_hash: String,
    pub chain: String,
}

pub(crate) fn read_latest_checkpoint_ref(
    pack: &Path,
) -> Result<Option<LatestCheckpointRef>, Error> {
    let path = pack.join(LATEST_CHECKPOINT_REF);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|_| {
        Error::new(
            &path,
            Reason::StoreIo,
            "the latest checkpoint could not be read",
        )
    })?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|err| Error::new(&path, Reason::JournalDiverged, &err.to_string()))?;
    let rules_rev = value.get("rules_rev").and_then(|rev| rev.as_u64());
    if let Err(reason) = store::check_rules_rev(rules_rev.unwrap_or(0)) {
        return Err(Error::new(&path, reason, "written by older rules"));
    }
    Ok(Some(parse_json(LATEST_CHECKPOINT_REF, &text)?))
}

/// The last line a verification passed, or `None` when none has.
pub(crate) fn read_verified_ref(pack: &Path) -> Result<Option<records::VerifiedRef>, Error> {
    let path = pack.join(VERIFIED_REF);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|_| Error::new(&path, Reason::StoreIo, "the verified ref could not be read"))?;
    Ok(Some(parse_json(VERIFIED_REF, &text)?))
}

/// `true` when a save at `state_rev` claims the latest checkpoint's `state_rev` but not its
/// `bytes`. A save from before that checkpoint is one that did not land, not an edit.
pub(crate) fn is_edit_of_latest_checkpoint(
    pack: &Path,
    state_rev: u64,
    bytes: &[u8],
) -> Result<bool, Error> {
    Ok(read_latest_checkpoint_ref(pack)?.is_some_and(|latest| {
        latest.state_rev == state_rev && latest.state_hash != compute_blake2s_tagged(bytes)
    }))
}

fn parse_json<T: DeserializeOwned>(file: &str, text: &str) -> Result<T, Error> {
    let mut de = serde_json::Deserializer::from_str(text.trim_end());
    serde_path_to_error::deserialize(&mut de)
        .map_err(|err| Error::new(Path::new(file), Reason::JournalDiverged, &err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latest_checkpoint_ref_from_other_rules_is_refused() {
        let pack = crate::testing::copy_pack("docks", "other-rules-checkpoint-ref");
        let path = pack.join(LATEST_CHECKPOINT_REF);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let older = LatestCheckpointRef {
            rules_rev: store::RULES_REV - 1,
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
