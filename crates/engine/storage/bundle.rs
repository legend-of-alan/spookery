//! Append-only journal bundles. A bundle is one file per checkpoint interval, its bytes as
//! `journal::compression` stores them. A closed bundle is never appended to again.
//!
//! `journal/base.yaml` is the base, written the first time a checkpoint replaces `save.yaml`, and
//! rewritten by a trim with the checkpoint that ended the last bundle it removes. Before that,
//! `save.yaml` is still the base.

pub(crate) mod refs;
pub(crate) mod tip;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::hash::compute_blake2s_tagged;
use crate::storage::durability::refuse_io;
use crate::storage::journal;
use crate::storage::journal::encoding::{self, DecodeError};
use crate::storage::journal::line;
use crate::storage::save;
use crate::Reason;

/// The suffix of the open bundle's file, and of a closed one's.
pub(crate) const OPEN: &str = ".frames";
pub(crate) const CLOSED: &str = ".jsonl.gz";

pub(crate) const JOURNAL_DIR: &str = "state/journal";
pub(crate) const BASE_FILE: &str = "state/journal/base.yaml";

pub(crate) const CHECKPOINTS_DIR: &str = "state/checkpoints";
const CHECKPOINT_SUFFIX: &str = ".yaml";

/// The file a checkpoint at `state_rev` writes.
pub(crate) fn build_checkpoint_path(pack: &Path, state_rev: u64) -> PathBuf {
    pack.join(CHECKPOINTS_DIR)
        .join(format!("{state_rev}{CHECKPOINT_SUFFIX}"))
}

/// Each checkpoint file under `state/checkpoints`, with the `state_rev` its name gives. Other
/// files there are left out.
pub(crate) fn list_checkpoints(pack: &Path) -> Result<Vec<(u64, PathBuf)>, Reason> {
    let checkpoints_dir = pack.join(CHECKPOINTS_DIR);
    if !checkpoints_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut checkpoints = Vec::new();
    for entry in fs::read_dir(&checkpoints_dir).map_err(refuse_io)? {
        let entry = entry.map_err(refuse_io)?;
        let file_name = entry.file_name();
        let state_rev = (file_name.to_str())
            .and_then(|file_name| file_name.strip_suffix(CHECKPOINT_SUFFIX))
            .filter(|digits| digits.chars().all(|ch| ch.is_ascii_digit()))
            .and_then(|digits| digits.parse().ok());
        if let Some(state_rev) = state_rev {
            checkpoints.push((state_rev, entry.path()));
        }
    }
    Ok(checkpoints)
}

/// The bytes of the base the journal starts from, the file `find_base` names.
pub(crate) fn read_base(pack: &Path) -> Result<Vec<u8>, Reason> {
    save::file::read_bytes(&pack.join(find_base(pack)))
}

/// The file the journal starts from, relative to `pack`: `journal/base.yaml`, or `save.yaml`
/// before the first checkpoint writes it. A trim rewrites `journal/base.yaml`.
fn find_base(pack: &Path) -> &'static str {
    if pack.join(BASE_FILE).exists() {
        BASE_FILE
    } else {
        save::FILE
    }
}

/// Parse every complete line. A torn last line is left unread.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn read_lines(pack: &Path) -> Result<Vec<line::Line>, journal::Error> {
    Ok(flatten(read_lines_by_file(pack)?))
}

/// Every line of `bundles`, in file order.
pub(crate) fn flatten(bundles: Vec<(String, Vec<line::Line>)>) -> Vec<line::Line> {
    bundles.into_iter().flat_map(|(_, lines)| lines).collect()
}

/// Whether the pack has committed a round, by the latest checkpoint, the open bundle's lines after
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
    let bundle_file = bundle_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    read_one(&bundle_file, &bundle_path)
}

/// Lines in each bundle, in file order. A torn end is not included.
pub(crate) fn read_lines_by_file(
    pack: &Path,
) -> Result<Vec<(String, Vec<line::Line>)>, journal::Error> {
    let mut out = Vec::new();
    for (bundle_file, bundle_path) in list(pack)? {
        let lines = read_one(&bundle_file, &bundle_path)?;
        out.push((bundle_file, lines));
    }
    Ok(out)
}

/// Every complete line, newest first. A bundle is read only once the lines after it are taken.
pub(crate) fn read_newest_first(
    pack: &Path,
) -> Result<impl Iterator<Item = Result<line::Line, journal::Error>>, journal::Error> {
    let bundles = list(pack)?.into_iter().rev();
    Ok(bundles.flat_map(
        |(bundle_file, bundle_path)| match read_one(&bundle_file, &bundle_path) {
            Ok(lines) => lines.into_iter().rev().map(Ok).collect(),
            Err(error) => vec![Err(error)],
        },
    ))
}

/// The lines of the one bundle `bundle_file` at `bundle_path`, in file order, each change line with
/// its text hash, and in an open bundle its checksum. A torn end is not included.
pub(crate) fn read_one(
    bundle_file: &str,
    bundle_path: &Path,
) -> Result<Vec<line::Line>, journal::Error> {
    let mut position = encoding::BundlePosition::default();
    let mut lines = Vec::new();
    for (line_index, (stored, checksum)) in read_texts(bundle_file, bundle_path)?
        .into_iter()
        .enumerate()
    {
        let stored = stored.trim_end();
        let mut line = decode_line(bundle_file, line_index, stored, &mut position)?;
        if let line::Line::Change(change) = &mut line {
            change.text_hash = encoding::hash_text(stored);
            change.checksum = checksum;
        }
        lines.push(line);
    }
    Ok(lines)
}

/// The stored lines of the bundle `bundle_file` at `bundle_path`, each with its newline and its
/// checksum, which is empty in a closed bundle. A torn end is not included.
pub(crate) fn read_texts(
    bundle_file: &str,
    bundle_path: &Path,
) -> Result<Vec<(String, String)>, journal::Error> {
    if bundle_file.ends_with(OPEN) {
        return Ok(read_open_texts(bundle_file, bundle_path)?.0);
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
    bundle_file: &str,
    bundle_path: &Path,
) -> Result<(Vec<(String, String)>, usize), journal::Error> {
    let bytes = read_file(bundle_path)?;
    journal::compression::decode_open_lines(&bytes).map_err(|detail| {
        journal::Error::new(Path::new(bundle_file), Reason::JournalDiverged, &detail)
    })
}

fn read_file(file_path: &Path) -> Result<Vec<u8>, journal::Error> {
    fs::read(file_path).map_err(|error| {
        journal::Error::new(
            file_path,
            refuse_io(error),
            "the journal bundle could not be read",
        )
    })
}

fn decode_line(
    bundle_file: &str,
    line_index: usize,
    stored: &str,
    position: &mut encoding::BundlePosition,
) -> Result<line::Line, journal::Error> {
    encoding::decode(stored, position)
        .map_err(|error| build_line_error(bundle_file, position, line_index, error))
}

/// The journal error of the line at `line_index` of `bundle_file`, which follows `position` and
/// does not read.
fn build_line_error(
    bundle_file: &str,
    position: &encoding::BundlePosition,
    line_index: usize,
    error: DecodeError,
) -> journal::Error {
    match error {
        DecodeError::RulesRev => journal::Error::new(
            Path::new(bundle_file),
            Reason::RulesRevMismatch,
            "written by older rules",
        ),
        DecodeError::Diverged(detail) => journal::Error::new(
            Path::new(bundle_file),
            Reason::JournalDiverged,
            &format!("{}: {detail}", position.render_line(line_index)),
        ),
    }
}

/// The open bundle, if there is one.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn find_open(pack: &Path) -> Option<PathBuf> {
    let files = list(pack).ok()?;
    let (bundle_file, bundle_path) = files.last()?;
    if bundle_file.ends_with(OPEN) {
        Some(bundle_path.clone())
    } else {
        None
    }
}

/// The checkpoint line at the end of an open bundle, if that is the last line.
pub(crate) fn read_trailing_checkpoint(bundle_path: &Path) -> Option<line::Checkpoint> {
    let bundle_file = bundle_path.file_name()?.to_string_lossy().to_string();
    if bundle_file.ends_with(OPEN)
        && !journal::compression::ends_with_checkpoint(&fs::read(bundle_path).ok()?)
    {
        return None;
    }
    match read_one(&bundle_file, bundle_path).ok()?.pop()? {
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
    let index = files.last().map_or(0, |(bundle_file, _)| {
        parse_index(bundle_file).unwrap_or(0).saturating_add(1)
    });
    build_open_path(pack, index)
}

/// The path of the open bundle with index `index`. The file may not exist yet.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn build_open_path(pack: &Path, index: u32) -> PathBuf {
    pack.join(JOURNAL_DIR)
        .join(format!("bundle-{index:04}{OPEN}"))
}

/// The bundles under `state/journal`, in index order, a closed one over an open one.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn list(pack: &Path) -> Result<Vec<(String, PathBuf)>, journal::Error> {
    let mut by_index: BTreeMap<u32, (String, PathBuf)> = BTreeMap::new();
    for (index, bundle_file, bundle_path) in list_files(pack)? {
        if bundle_file.ends_with(CLOSED) || !by_index.contains_key(&index) {
            by_index.insert(index, (bundle_file, bundle_path));
        }
    }
    Ok(by_index.into_values().collect())
}

/// Every open bundle's path, in index order, even one with a closed bundle beside it, which `list`
/// leaves out.
pub(crate) fn list_open(pack: &Path) -> Result<Vec<PathBuf>, journal::Error> {
    let open_bundle_paths = (list_files(pack)?.into_iter())
        .filter(|(_, bundle_file, _)| bundle_file.ends_with(OPEN))
        .map(|(_, _, bundle_path)| bundle_path);
    Ok(open_bundle_paths.collect())
}

/// Every bundle file under `state/journal`, in index order, with its index and file name.
fn list_files(pack: &Path) -> Result<Vec<(u32, String, PathBuf)>, journal::Error> {
    let journal_dir = pack.join(JOURNAL_DIR);
    if !journal_dir.is_dir() {
        return Ok(Vec::new());
    }
    let unreadable = |error| {
        journal::Error::new(
            &journal_dir,
            refuse_io(error),
            "the journal directory could not be read",
        )
    };
    let mut files = Vec::new();
    for entry in fs::read_dir(&journal_dir).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let bundle_file = entry.file_name().to_string_lossy().into_owned();
        if let Some(index) = parse_index(&bundle_file) {
            files.push((index, bundle_file, entry.path()));
        }
    }
    files.sort();
    Ok(files)
}

fn parse_index(bundle_file: &str) -> Option<u32> {
    let rest = bundle_file.strip_prefix("bundle-")?;
    let digits = rest
        .strip_suffix(CLOSED)
        .or_else(|| rest.strip_suffix(OPEN))?;
    if !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}
