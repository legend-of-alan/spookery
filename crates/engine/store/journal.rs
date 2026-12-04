//! Append-only journal bundles. Each record's chain hash is the Blake2s of the previous record's
//! chain and this record's stored text, derived as the bundle is read from the chain it states at
//! its start. A bundle is one file per checkpoint interval, its bytes as `bundle` stores them. A
//! closed bundle is never appended to again.
//!
//! `journal/base.yaml` is the base snapshot, written the first time a
//! checkpoint replaces `save.yaml`. Before that, `save.yaml` is still the base.

pub(crate) mod refs;
pub(crate) mod tip;

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::format::line::{self, Cursor, DecodeError};
use crate::format::records::{self, CheckpointRecord};
use crate::format::save;
use crate::format::{self, bundle};
use crate::hash::compute_blake2s_tagged;
use crate::store::durability::refuse_io;
use crate::Reason;

/// The suffix of the open bundle's file, and of a closed one's.
pub(crate) const OPEN: &str = ".frames";
pub(crate) const CLOSED: &str = ".jsonl.gz";

pub(crate) const BASE_FILE: &str = "state/journal/base.yaml";

/// The snapshot file a checkpoint at `state_rev` writes.
pub(crate) fn build_checkpoint_path(pack: &Path, state_rev: u64) -> PathBuf {
    pack.join("state/checkpoints")
        .join(format!("{state_rev}.yaml"))
}

/// Read a save or base snapshot. A missing one is `NOT_IN_SPEC`; any other error is the disk's.
pub(crate) fn read_save(path: &Path) -> Result<Vec<u8>, Reason> {
    fs::read(path).map_err(|err| match err.kind() {
        ErrorKind::NotFound => Reason::NotInSpec,
        _ => refuse_io(err),
    })
}

/// The bytes of the base the journal starts from, the file `find_base` names.
pub(crate) fn read_base(pack: &Path) -> Result<Vec<u8>, Reason> {
    read_save(&pack.join(find_base(pack)))
}

/// The file the journal starts from, relative to `pack`: `journal/base.yaml`, or `save.yaml`
/// before the first checkpoint writes it.
fn find_base(pack: &Path) -> &'static str {
    if pack.join(BASE_FILE).exists() {
        BASE_FILE
    } else {
        save::FILE
    }
}

/// Parse every complete record. A torn last line is left unread. The chain is not checked.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn read_records(pack: &Path) -> Result<Vec<records::Record>, format::JournalError> {
    Ok(flatten_bundles(read_bundle_records(pack)?))
}

/// Read the bundles and check that each one starts at the chain the one before it ends at, the
/// first at the hash of `base`.
pub(crate) fn read_checked_records(
    pack: &Path,
    base: &[u8],
) -> Result<Vec<records::Record>, format::JournalError> {
    let bundles = read_bundle_records(pack)?;
    check_chain(base, &bundles)?;
    Ok(flatten_bundles(bundles))
}

/// Every record of `bundles`, in file order.
pub(crate) fn flatten_bundles(
    bundles: Vec<(String, Vec<records::Record>)>,
) -> Vec<records::Record> {
    bundles
        .into_iter()
        .flat_map(|(_, records)| records)
        .collect()
}

/// Each bundle starts at the chain the one before it ends at, the first at the hash of `base`. A
/// bundle that ends elsewhere is named.
pub(crate) fn check_chain(
    base: &[u8],
    bundles: &[(String, Vec<records::Record>)],
) -> Result<(), format::JournalError> {
    let mut prev = (String::new(), compute_blake2s_tagged(base));
    for (bundle, records) in bundles {
        let Some(first) = records.first() else {
            continue;
        };
        if first.prev() != prev.1 {
            let named = if prev.0.is_empty() { bundle } else { &prev.0 };
            return Err(format::JournalError::new(
                Path::new(named),
                Reason::JournalDiverged,
                "the record does not follow the previous hash",
            ));
        }
        let last = records.last().expect("a bundle with a first record");
        prev = (bundle.clone(), last.chain().to_string());
    }
    Ok(())
}

/// Whether the pack has played a round, by the latest checkpoint, the open bundle's records after
/// it and the save's `round_index`. The save alone answers when the journal was deleted. A journal
/// that cannot be read is an error even when the save answers.
pub(crate) fn has_round(pack: &Path, round_index: u64) -> Result<bool, format::JournalError> {
    let checkpoint_ref = refs::read_latest_checkpoint_ref(pack)?;
    let is_round = |record: &records::Record| match record {
        records::Record::Change(line) => !line.rounds.is_empty(),
        records::Record::Checkpoint(_) => false,
    };
    let has_open_round = read_open_records(pack)?.iter().any(is_round);
    Ok(checkpoint_ref.is_some_and(|latest| latest.round_index > 0)
        || has_open_round
        || round_index > 0)
}

/// Records in the open bundle. Closed bundles stay unread.
pub(crate) fn read_open_records(pack: &Path) -> Result<Vec<records::Record>, format::JournalError> {
    let Some(path) = find_open_bundle(pack) else {
        return Ok(Vec::new());
    };
    let bundle = path.file_name().unwrap_or_default().to_string_lossy();
    read_one_bundle(&bundle, &path)
}

/// The hash of the base, which the first bundle starts its chain at.
fn hash_base(pack: &Path) -> Result<String, format::JournalError> {
    let base = find_base(pack);
    let bytes = read_save(&pack.join(base)).map_err(|reason| {
        format::JournalError::new(Path::new(base), reason, "the base could not be read")
    })?;
    Ok(compute_blake2s_tagged(&bytes))
}

/// Records in each bundle, in file order. A torn end is not included.
pub(crate) fn read_bundle_records(
    pack: &Path,
) -> Result<Vec<(String, Vec<records::Record>)>, format::JournalError> {
    let mut out = Vec::new();
    for (bundle, path) in list_bundles(pack)? {
        let records = read_one_bundle(&bundle, &path)?;
        out.push((bundle, records));
    }
    Ok(out)
}

/// The records of the one bundle `bundle` at `path`, in file order, each change line of an open
/// bundle with its state check. A torn end is not included.
pub(crate) fn read_one_bundle(
    bundle: &str,
    path: &Path,
) -> Result<Vec<records::Record>, format::JournalError> {
    let mut cursor = Cursor::default();
    let mut records = Vec::new();
    for (at, (stored, check)) in read_bundle_lines(bundle, path)?.into_iter().enumerate() {
        let mut record = decode_line(bundle, at, stored.trim_end(), &mut cursor)?;
        if let records::Record::Change(line) = &mut record {
            line.check = check;
        }
        records.push(record);
    }
    Ok(records)
}

/// The stored lines of the bundle `bundle` at `path`, each with its newline and its state check,
/// which is empty in a closed bundle. A torn end is not included.
pub(crate) fn read_bundle_lines(
    bundle: &str,
    path: &Path,
) -> Result<Vec<(String, String)>, format::JournalError> {
    if bundle.ends_with(OPEN) {
        return Ok(read_open_lines(bundle, path)?.0);
    }
    let bytes = read_file(path)?;
    let undecoded = || {
        format::JournalError::new(
            path,
            Reason::JournalDiverged,
            "the journal bundle could not be decoded",
        )
    };
    let bytes = bundle::gunzip_bytes(&bytes).map_err(|_| undecoded())?;
    let text = String::from_utf8(bytes).map_err(|_| undecoded())?;
    let lines = text
        .split_inclusive('\n')
        .filter(|stored| stored.ends_with('\n'));
    Ok(lines
        .map(|stored| (stored.to_string(), String::new()))
        .collect())
}

/// The lines of the open bundle at `path`, and the byte length of those that are whole.
pub(crate) fn read_open_lines(
    bundle: &str,
    path: &Path,
) -> Result<(Vec<(String, String)>, usize), format::JournalError> {
    let bytes = read_file(path)?;
    bundle::decode_open_lines(&bytes).map_err(|detail| {
        format::JournalError::new(Path::new(bundle), Reason::JournalDiverged, &detail)
    })
}

fn read_file(path: &Path) -> Result<Vec<u8>, format::JournalError> {
    fs::read(path).map_err(|_| {
        format::JournalError::new(
            path,
            Reason::StoreIo,
            "the journal bundle could not be read",
        )
    })
}

fn decode_line(
    bundle: &str,
    at: usize,
    stored: &str,
    cursor: &mut Cursor,
) -> Result<records::Record, format::JournalError> {
    line::decode(stored, cursor).map_err(|error| name_line_error(bundle, cursor, at, error))
}

/// The journal error of the line at 0-based `at` of `bundle`, which follows `cursor` and does not
/// read.
fn name_line_error(
    bundle: &str,
    cursor: &Cursor,
    at: usize,
    error: DecodeError,
) -> format::JournalError {
    match error {
        DecodeError::RulesRev => format::JournalError::new(
            Path::new(bundle),
            Reason::RulesRevMismatch,
            "written by older rules",
        ),
        DecodeError::Diverged(detail) => format::JournalError::new(
            Path::new(bundle),
            Reason::JournalDiverged,
            &format!("{}: {detail}", cursor.name_line(at)),
        ),
    }
}

/// The open bundle, if there is one.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn find_open_bundle(pack: &Path) -> Option<PathBuf> {
    let files = list_bundles(pack).ok()?;
    let (bundle, path) = files.last()?;
    if bundle.ends_with(OPEN) {
        Some(path.clone())
    } else {
        None
    }
}

/// Checkpoint record at the end of an open bundle, if that is the last line.
pub(crate) fn read_trailing_checkpoint(path: &Path) -> Option<CheckpointRecord> {
    let bundle = path.file_name()?.to_string_lossy().to_string();
    if bundle.ends_with(OPEN) && !bundle::ends_with_checkpoint(&fs::read(path).ok()?) {
        return None;
    }
    match read_one_bundle(&bundle, path).ok()?.pop()? {
        records::Record::Checkpoint(record) => Some(record),
        records::Record::Change(_) => None,
    }
}

/// The checkpoint hash is already in `save.yaml`, so the bundle is complete.
/// Until then it stays the open bundle and startup can still replay it.
pub(crate) fn has_saved_checkpoint(pack: &Path, path: &Path) -> bool {
    read_trailing_checkpoint(path)
        .is_some_and(|checkpoint| hashes_to(&pack.join(save::FILE), &checkpoint.state_hash))
}

/// The file at `path` can be read and its bytes hash to `hash`.
pub(crate) fn hashes_to(path: &Path, hash: &str) -> bool {
    fs::read(path).is_ok_and(|bytes| compute_blake2s_tagged(&bytes) == hash)
}

/// Next append lands here. The file may not exist yet.
/// An open bundle that already ends in a checkpoint the save has is skipped, so a gzip that did
/// not finish cannot take the next round.
pub(crate) fn build_next_bundle_path(pack: &Path) -> PathBuf {
    if let Some(path) = find_open_bundle(pack).filter(|path| !has_saved_checkpoint(pack, path)) {
        return path;
    }
    let files = list_bundles(pack).unwrap_or_default();
    let index = files.last().map_or(0, |(bundle, _)| {
        parse_bundle_index(bundle).unwrap_or(0).saturating_add(1)
    });
    pack.join("state/journal")
        .join(format!("bundle-{index:04}{OPEN}"))
}

/// The bundles under `state/journal`, in index order, a closed one over an open one.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn list_bundles(pack: &Path) -> Result<Vec<(String, PathBuf)>, format::JournalError> {
    let dir = pack.join("state/journal");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let unreadable = || {
        format::JournalError::new(
            &dir,
            Reason::StoreIo,
            "the journal directory could not be read",
        )
    };
    let entries = fs::read_dir(&dir).map_err(|_| unreadable())?;
    let mut by_index: BTreeMap<u32, (String, PathBuf)> = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|_| unreadable())?;
        let bundle = entry.file_name();
        let bundle = bundle.to_string_lossy().into_owned();
        let Some(index) = parse_bundle_index(&bundle) else {
            continue;
        };
        let replace = match by_index.get(&index) {
            Some((have, _)) => bundle.ends_with(CLOSED) || !have.ends_with(CLOSED),
            None => true,
        };
        if replace {
            by_index.insert(index, (bundle, entry.path()));
        }
    }
    Ok(by_index.into_values().collect())
}

pub(crate) fn parse_bundle_index(bundle: &str) -> Option<u32> {
    let rest = bundle.strip_prefix("bundle-")?;
    let digits = rest
        .strip_suffix(CLOSED)
        .or_else(|| rest.strip_suffix(OPEN))?;
    if digits.len() != 4 || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}
