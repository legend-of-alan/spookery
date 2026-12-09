//! Append-only journal bundles. Each line's chain hash is the Blake2s of the previous line's chain
//! and this line's stored text, derived as the bundle is read from the chain it states at its
//! start. A bundle is one file per checkpoint interval, its bytes as `journal::compression` stores
//! them. A closed bundle is never appended to again.
//!
//! `journal/base.yaml` is the base, written the first time a
//! checkpoint replaces `save.yaml`. Before that, `save.yaml` is still the base.

pub(crate) mod refs;
pub(crate) mod tip;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::hash::compute_blake2s_tagged;
use crate::store::journal;
use crate::store::journal::encoding::{self, DecodeError};
use crate::store::journal::line;
use crate::store::save;
use crate::Reason;

/// The suffix of the open bundle's file, and of a closed one's.
pub(crate) const OPEN: &str = ".frames";
pub(crate) const CLOSED: &str = ".jsonl.gz";

pub(crate) const BASE_FILE: &str = "state/journal/base.yaml";

/// The file a checkpoint at `state_rev` writes.
pub(crate) fn build_checkpoint_path(pack: &Path, state_rev: u64) -> PathBuf {
    pack.join("state/checkpoints")
        .join(format!("{state_rev}.yaml"))
}

/// The bytes of the base the journal starts from, the file `find_base` names.
pub(crate) fn read_base(pack: &Path) -> Result<Vec<u8>, Reason> {
    save::file::read_bytes(&pack.join(find_base(pack)))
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

/// Parse every complete line. A torn last line is left unread. The chain is not checked.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn read_lines(pack: &Path) -> Result<Vec<line::Line>, journal::Error> {
    Ok(flatten(read_lines_by_file(pack)?))
}

/// Read the bundles and check that each one starts at the chain the one before it ends at, the
/// first at the hash of `base`.
pub(crate) fn read_checked_lines(
    pack: &Path,
    base: &[u8],
) -> Result<Vec<line::Line>, journal::Error> {
    let bundles = read_lines_by_file(pack)?;
    check_chain(base, &bundles)?;
    Ok(flatten(bundles))
}

/// Every line of `bundles`, in file order.
pub(crate) fn flatten(bundles: Vec<(String, Vec<line::Line>)>) -> Vec<line::Line> {
    bundles.into_iter().flat_map(|(_, lines)| lines).collect()
}

/// Each bundle starts at the chain the one before it ends at, the first at the hash of `base`. A
/// bundle that ends elsewhere is named.
pub(crate) fn check_chain(
    base: &[u8],
    bundles: &[(String, Vec<line::Line>)],
) -> Result<(), journal::Error> {
    let mut prev = (String::new(), compute_blake2s_tagged(base));
    for (bundle, lines) in bundles {
        let Some(first) = lines.first() else {
            continue;
        };
        if first.prev() != prev.1 {
            let named = if prev.0.is_empty() { bundle } else { &prev.0 };
            return Err(journal::Error::new(
                Path::new(named),
                Reason::JournalDiverged,
                "the line does not follow the previous hash",
            ));
        }
        let last = lines.last().expect("a bundle with a first line");
        prev = (bundle.clone(), last.chain().to_string());
    }
    Ok(())
}

/// Whether the pack has played a round, by the latest checkpoint, the open bundle's lines after
/// it and the save's `round_index`. The save alone answers when the journal was deleted. A journal
/// that cannot be read is an error even when the save answers.
pub(crate) fn has_round(pack: &Path, round_index: u64) -> Result<bool, journal::Error> {
    let checkpoint_ref = refs::read_latest_checkpoint(pack)?;
    let is_round = |line: &line::Line| match line {
        line::Line::Change(change) => !change.rounds.is_empty(),
        line::Line::Checkpoint(_) => false,
    };
    let has_open_round = read_open_lines(pack)?.iter().any(is_round);
    Ok(checkpoint_ref.is_some_and(|latest| latest.round_index > 0)
        || has_open_round
        || round_index > 0)
}

/// Lines in the open bundle. Closed bundles stay unread.
pub(crate) fn read_open_lines(pack: &Path) -> Result<Vec<line::Line>, journal::Error> {
    let Some(bundle_path) = find_open(pack) else {
        return Ok(Vec::new());
    };
    let bundle = bundle_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    read_one(&bundle, &bundle_path)
}

/// The hash of the base, which the first bundle starts its chain at.
fn hash_base(pack: &Path) -> Result<String, journal::Error> {
    let base = find_base(pack);
    let bytes = save::file::read_bytes(&pack.join(base)).map_err(|reason| {
        journal::Error::new(Path::new(base), reason, "the base could not be read")
    })?;
    Ok(compute_blake2s_tagged(&bytes))
}

/// Lines in each bundle, in file order. A torn end is not included.
pub(crate) fn read_lines_by_file(
    pack: &Path,
) -> Result<Vec<(String, Vec<line::Line>)>, journal::Error> {
    let mut out = Vec::new();
    for (bundle, bundle_path) in list(pack)? {
        let lines = read_one(&bundle, &bundle_path)?;
        out.push((bundle, lines));
    }
    Ok(out)
}

/// The lines of the one bundle `bundle` at `bundle_path`, in file order, each change line of an
/// open bundle with its state checksum. A torn end is not included.
pub(crate) fn read_one(
    bundle: &str,
    bundle_path: &Path,
) -> Result<Vec<line::Line>, journal::Error> {
    let mut position = encoding::Position::default();
    let mut lines = Vec::new();
    for (at, (stored, state_checksum)) in read_texts(bundle, bundle_path)?.into_iter().enumerate() {
        let mut line = decode_line(bundle, at, stored.trim_end(), &mut position)?;
        if let line::Line::Change(change) = &mut line {
            change.state_checksum = state_checksum;
        }
        lines.push(line);
    }
    Ok(lines)
}

/// The stored lines of the bundle `bundle` at `bundle_path`, each with its newline and its state
/// checksum, which is empty in a closed bundle. A torn end is not included.
pub(crate) fn read_texts(
    bundle: &str,
    bundle_path: &Path,
) -> Result<Vec<(String, String)>, journal::Error> {
    if bundle.ends_with(OPEN) {
        return Ok(read_open_texts(bundle, bundle_path)?.0);
    }
    let bytes = read_file(bundle_path)?;
    let undecoded = || {
        journal::Error::new(
            bundle_path,
            Reason::JournalDiverged,
            "the journal bundle could not be decoded",
        )
    };
    let bytes = journal::compression::gunzip_bytes(&bytes).map_err(|_| undecoded())?;
    let text = String::from_utf8(bytes).map_err(|_| undecoded())?;
    let lines = text
        .split_inclusive('\n')
        .filter(|stored| stored.ends_with('\n'));
    Ok(lines
        .map(|stored| (stored.to_string(), String::new()))
        .collect())
}

/// The lines of the open bundle at `bundle_path`, and the byte length of those that are whole.
pub(crate) fn read_open_texts(
    bundle: &str,
    bundle_path: &Path,
) -> Result<(Vec<(String, String)>, usize), journal::Error> {
    let bytes = read_file(bundle_path)?;
    journal::compression::decode_open_lines(&bytes)
        .map_err(|detail| journal::Error::new(Path::new(bundle), Reason::JournalDiverged, &detail))
}

fn read_file(file_path: &Path) -> Result<Vec<u8>, journal::Error> {
    fs::read(file_path).map_err(|_| {
        journal::Error::new(
            file_path,
            Reason::StoreIo,
            "the journal bundle could not be read",
        )
    })
}

fn decode_line(
    bundle: &str,
    at: usize,
    stored: &str,
    position: &mut encoding::Position,
) -> Result<line::Line, journal::Error> {
    encoding::decode(stored, position).map_err(|error| name_line_error(bundle, position, at, error))
}

/// The journal error of the line at 0-based `at` of `bundle`, which follows `position` and does not
/// read.
fn name_line_error(
    bundle: &str,
    position: &encoding::Position,
    at: usize,
    error: DecodeError,
) -> journal::Error {
    match error {
        DecodeError::RulesRev => journal::Error::new(
            Path::new(bundle),
            Reason::RulesRevMismatch,
            "written by older rules",
        ),
        DecodeError::Diverged(detail) => journal::Error::new(
            Path::new(bundle),
            Reason::JournalDiverged,
            &format!("{}: {detail}", position.name_line(at)),
        ),
    }
}

/// The open bundle, if there is one.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn find_open(pack: &Path) -> Option<PathBuf> {
    let files = list(pack).ok()?;
    let (bundle, bundle_path) = files.last()?;
    if bundle.ends_with(OPEN) {
        Some(bundle_path.clone())
    } else {
        None
    }
}

/// The checkpoint line at the end of an open bundle, if that is the last line.
pub(crate) fn read_trailing_checkpoint(bundle_path: &Path) -> Option<line::Checkpoint> {
    let bundle = bundle_path.file_name()?.to_string_lossy().to_string();
    if bundle.ends_with(OPEN)
        && !journal::compression::ends_with_checkpoint(&fs::read(bundle_path).ok()?)
    {
        return None;
    }
    match read_one(&bundle, bundle_path).ok()?.pop()? {
        line::Line::Checkpoint(checkpoint) => Some(checkpoint),
        line::Line::Change(_) => None,
    }
}

/// The checkpoint hash is already in `save.yaml`, so the bundle is complete.
/// Until then it stays the open bundle and startup can still replay it.
fn has_saved_checkpoint(pack: &Path, bundle_path: &Path) -> bool {
    read_trailing_checkpoint(bundle_path)
        .is_some_and(|checkpoint| hashes_to(&pack.join(save::FILE), &checkpoint.state_hash))
}

/// The file at `file_path` can be read and its bytes hash to `hash`.
pub(crate) fn hashes_to(file_path: &Path, hash: &str) -> bool {
    fs::read(file_path).is_ok_and(|bytes| compute_blake2s_tagged(&bytes) == hash)
}

/// Next append lands here. The file may not exist yet.
/// An open bundle that already ends in a checkpoint the save has is skipped, so a gzip that did
/// not finish cannot take the next round.
pub(crate) fn build_next_path(pack: &Path) -> PathBuf {
    if let Some(bundle_path) =
        find_open(pack).filter(|bundle_path| !has_saved_checkpoint(pack, bundle_path))
    {
        return bundle_path;
    }
    let files = list(pack).unwrap_or_default();
    let index = files.last().map_or(0, |(bundle, _)| {
        parse_index(bundle).unwrap_or(0).saturating_add(1)
    });
    build_open_path(pack, index)
}

/// The path of the open bundle with index `index`. The file may not exist yet.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn build_open_path(pack: &Path, index: u32) -> PathBuf {
    pack.join("state/journal")
        .join(format!("bundle-{index:04}{OPEN}"))
}

/// The bundles under `state/journal`, in index order, a closed one over an open one.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn list(pack: &Path) -> Result<Vec<(String, PathBuf)>, journal::Error> {
    let journal_dir = pack.join("state/journal");
    if !journal_dir.is_dir() {
        return Ok(Vec::new());
    }
    let unreadable = || {
        journal::Error::new(
            &journal_dir,
            Reason::StoreIo,
            "the journal directory could not be read",
        )
    };
    let entries = fs::read_dir(&journal_dir).map_err(|_| unreadable())?;
    let mut by_index: BTreeMap<u32, (String, PathBuf)> = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|_| unreadable())?;
        let bundle = entry.file_name();
        let bundle = bundle.to_string_lossy().into_owned();
        let Some(index) = parse_index(&bundle) else {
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

pub(crate) fn parse_index(bundle: &str) -> Option<u32> {
    let rest = bundle.strip_prefix("bundle-")?;
    let digits = rest
        .strip_suffix(CLOSED)
        .or_else(|| rest.strip_suffix(OPEN))?;
    if digits.len() < 4 || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::parse_index;

    #[test]
    fn skips_files_with_short_or_non_digit_indexes() {
        assert_eq!(parse_index("bundle-123.jsonl.gz"), None);
        assert_eq!(parse_index("bundle-00a1.frames"), None);
    }
}
