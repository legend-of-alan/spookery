//! Append-only journal bundles. Each record carries `prev` and `chain`: `chain`
//! is the Blake2s of the previous record's chain and this record's own bytes.
//! A bundle is one file per checkpoint interval. The live bundle is uncompressed
//! JSONL. A closed bundle is gzip and is never appended to again.
//!
//! `journal/base.yaml` is the base snapshot, written the first time a
//! checkpoint replaces `save.yaml`. Before that, `save.yaml` is still the base.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::de::DeserializeOwned;

use crate::hash::compute_blake2s_tagged;
use crate::store;
use crate::store::durability::refuse_io;
use crate::store::records::{self, ChangeRecord, CheckpointRecord};
use crate::store::save;
use crate::Reason;

pub(crate) const BASE: &str = "state/journal/base.yaml";
pub(crate) const LATEST_CHECKPOINT_REF: &str = "state/journal/latest_checkpoint_ref.json";
pub(crate) const RULES_CHECKED_REF: &str = "state/journal/rules_checked_ref.json";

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

/// The latest checkpoint, written beside the bundles so startup can skip them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct LatestCheckpointRef {
    /// A file without `rules_rev` is refused.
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

/// The last rules check, or `None` when none has passed.
pub(crate) fn read_rules_checked_ref(
    pack: &Path,
) -> Result<Option<records::RulesCheckedRef>, Error> {
    let path = pack.join(RULES_CHECKED_REF);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|_| Error::new(&path, Reason::StoreIo, "the rules check could not be read"))?;
    Ok(Some(parse_json(RULES_CHECKED_REF, &text)?))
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

#[derive(Debug)]
pub struct Error {
    pub file: String,
    pub detail: String,
    pub reason: Reason,
}

impl Error {
    pub(crate) fn new(file: &Path, reason: Reason, detail: &str) -> Self {
        Self {
            file: file.to_string_lossy().replace('\\', "/"),
            detail: detail.to_string(),
            reason,
        }
    }
}

/// Parse every complete record. A torn last line is left unread. The chain is not checked.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn read_records(pack: &Path) -> Result<Vec<records::Record>, Error> {
    Ok(flatten_bundles(&read_bundle_records(pack)?))
}

/// Read the bundles and check that each record's chain matches the one before it.
pub(crate) fn read_checked_records(pack: &Path) -> Result<Vec<records::Record>, Error> {
    let bundles = read_bundle_records(pack)?;
    check_chain(pack, &bundles)?;
    Ok(flatten_bundles(&bundles))
}

/// Every record of `bundles`, in file order.
pub(crate) fn flatten_bundles(bundles: &[(String, Vec<records::Record>)]) -> Vec<records::Record> {
    bundles
        .iter()
        .flat_map(|(_, entries)| entries.clone())
        .collect()
}

pub(crate) fn check_chain(
    pack: &Path,
    bundles: &[(String, Vec<records::Record>)],
) -> Result<(), Error> {
    if bundles.iter().all(|(_, entries)| entries.is_empty()) {
        return Ok(());
    }
    let mut prev = hash_base(pack)?;
    for (bundle, entries) in bundles {
        for entry in entries {
            if entry.prev() != prev {
                return Err(Error::new(
                    Path::new(bundle),
                    Reason::JournalDiverged,
                    "the record does not follow the previous hash",
                ));
            }
            check_record_chain(bundle, entry)?;
            prev = entry.chain().to_string();
        }
    }
    Ok(())
}

/// Blake2s of `prev` and the record bytes with `chain` omitted.
pub(crate) fn hash_chain(prev: &str, body: &str) -> String {
    let mut bytes = Vec::with_capacity(prev.len() + 1 + body.len());
    bytes.extend(prev.as_bytes());
    bytes.push(0);
    bytes.extend(body.as_bytes());
    compute_blake2s_tagged(&bytes)
}

pub(crate) fn build_checkpoint(
    round_index: u64,
    state_rev: u64,
    state_hash: &str,
) -> records::Record {
    records::Record::Checkpoint(CheckpointRecord {
        round_index,
        state_rev,
        state_hash: state_hash.to_string(),
        prev: String::new(),
        chain: String::new(),
    })
}

/// Chain field of one committed line.
pub(crate) fn read_chain(line: &str) -> Result<String, Error> {
    let entry = parse_line("bundle", line.trim_end())?;
    Ok(entry.chain().to_string())
}

/// `prev` is the chain to continue. The returned line ends with a newline.
pub(crate) fn commit(entry: &records::Record, prev: &str) -> String {
    let mut record = entry.clone();
    record.set_prev(prev.to_string());
    record.set_chain(String::new());
    let body = emit_record(&record);
    let chain = hash_chain(prev, body.trim_end());
    record.set_chain(chain);
    emit_record(&record)
}

/// Chain of the last live record, or of the latest checkpoint when the live bundle is empty.
pub(crate) fn read_chain_tip(pack: &Path) -> Result<String, Error> {
    if let Some((bundle, text)) = read_live_bundle(pack)? {
        if let Some(line) = find_last_line(&text) {
            return check_line_chain(&bundle, line);
        }
    }
    if let Some(latest) = read_latest_checkpoint_ref(pack)? {
        return Ok(latest.chain);
    }
    hash_base(pack)
}

/// Whether the pack has played a round, by the latest checkpoint, the live records after it and
/// the save's `round_index`. The save alone answers when the journal was deleted. A journal that
/// cannot be read is an error even when the save answers.
pub(crate) fn has_round(pack: &Path, round_index: u64) -> Result<bool, Error> {
    let checkpoint_ref = read_latest_checkpoint_ref(pack)?;
    let is_round = |record: &records::Record| match record {
        records::Record::Change(line) => !line.rounds.is_empty(),
        records::Record::Checkpoint(_) => false,
    };
    let has_live_round = read_live_records(pack)?.iter().any(is_round);
    Ok(checkpoint_ref.is_some_and(|latest| latest.round_index > 0)
        || has_live_round
        || round_index > 0)
}

/// Records in the uncompressed live bundle. Closed bundles stay unread.
pub(crate) fn read_live_records(pack: &Path) -> Result<Vec<records::Record>, Error> {
    let Some((bundle, text)) = read_live_bundle(pack)? else {
        return Ok(Vec::new());
    };
    parse_complete(&bundle, &text)
}

/// Name and text of the uncompressed live bundle, if one is open.
fn read_live_bundle(pack: &Path) -> Result<Option<(String, String)>, Error> {
    let Some(path) = find_live_bundle(pack) else {
        return Ok(None);
    };
    let bundle = path.file_name().unwrap_or_default().to_string_lossy();
    Ok(Some((bundle.to_string(), read_bundle(&bundle, &path)?)))
}

fn hash_base(pack: &Path) -> Result<String, Error> {
    let base = pack.join(BASE);
    let path = if base.exists() {
        base
    } else {
        pack.join(save::FILE)
    };
    let bytes = fs::read(&path)
        .map_err(|_| Error::new(&path, Reason::StoreIo, "the snapshot could not be read"))?;
    Ok(compute_blake2s_tagged(&bytes))
}

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn find_latest_checkpoint(entries: &[records::Record]) -> Option<&CheckpointRecord> {
    entries.iter().rev().find_map(|entry| match entry {
        records::Record::Checkpoint(record) => Some(record),
        _ => None,
    })
}

/// Records in each bundle, in file order. A torn end is not included.
pub(crate) fn read_bundle_records(
    pack: &Path,
) -> Result<Vec<(String, Vec<records::Record>)>, Error> {
    let mut out = Vec::new();
    for (bundle, path) in list_bundles(pack)? {
        let entries = read_bundle_entries(&bundle, &path)?;
        out.push((bundle, entries));
    }
    Ok(out)
}

/// The records of the one bundle `bundle` at `path`, in file order. A torn end is not included.
pub(crate) fn read_bundle_entries(
    bundle: &str,
    path: &Path,
) -> Result<Vec<records::Record>, Error> {
    parse_complete(bundle, &read_bundle(bundle, path)?)
}

/// Uncompressed live bundle, if one is open.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn find_live_bundle(pack: &Path) -> Option<PathBuf> {
    let files = list_bundles(pack).ok()?;
    let (bundle, path) = files.last()?;
    if bundle.ends_with(".jsonl") {
        Some(path.clone())
    } else {
        None
    }
}

/// Checkpoint record at the end of an uncompressed bundle, if that is the last line.
pub(crate) fn read_trailing_checkpoint(path: &Path) -> Option<CheckpointRecord> {
    let text = fs::read_to_string(path).ok()?;
    let line = find_last_line(&text)?;
    match parse_line("bundle", line).ok()? {
        records::Record::Checkpoint(record) => Some(record),
        _ => None,
    }
}

/// The checkpoint hash is already in `save.yaml`, so the bundle is complete.
/// Until then it stays the live file and startup can still replay it.
pub(crate) fn has_saved_checkpoint(pack: &Path, path: &Path) -> bool {
    read_trailing_checkpoint(path)
        .is_some_and(|checkpoint| hashes_to(&pack.join(save::FILE), &checkpoint.state_hash))
}

/// The file at `path` can be read and its bytes hash to `hash`.
pub(crate) fn hashes_to(path: &Path, hash: &str) -> bool {
    fs::read(path).is_ok_and(|bytes| compute_blake2s_tagged(&bytes) == hash)
}

/// Next append lands here. The file may not exist yet.
/// An uncompressed bundle that already ends in a checkpoint the save has is skipped, so a
/// gzip that did not finish cannot take the next round.
pub(crate) fn build_next_bundle_path(pack: &Path) -> PathBuf {
    if let Some(path) = find_live_bundle(pack).filter(|path| !has_saved_checkpoint(pack, path)) {
        return path;
    }
    let files = list_bundles(pack).unwrap_or_default();
    let index = files.last().map_or(0, |(bundle, _)| {
        parse_bundle_index(bundle).unwrap_or(0).saturating_add(1)
    });
    pack.join("state/journal")
        .join(format!("bundle-{index:04}.jsonl"))
}

pub(crate) fn emit_record(record: &records::Record) -> String {
    let json = serde_json::to_string(record).expect("record");
    format!("{json}\n")
}

fn hash_record(entry: &records::Record) -> String {
    let mut bare = entry.clone();
    bare.set_chain(String::new());
    let body = emit_record(&bare);
    hash_chain(entry.prev(), body.trim_end())
}

pub(crate) fn parse_line(bundle: &str, line: &str) -> Result<records::Record, Error> {
    parse_json(bundle, line).map_err(|error| {
        let value: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
        let rules_rev = value.get("rules_rev").and_then(|rev| rev.as_u64());
        if let Some(Err(reason)) = rules_rev.map(store::check_rules_rev) {
            return Error::new(Path::new(bundle), reason, "written by older rules");
        }
        name_the_field(bundle, line, &value).unwrap_or(error)
    })
}

/// Serde buffers a tagged line, so its error loses the field and the column.
/// Blank the leading tag and read the body as that record to get them back.
fn name_the_field(bundle: &str, line: &str, value: &serde_json::Value) -> Option<Error> {
    let kind = value.get("kind")?.as_str()?;
    let tag = format!(r#"{{"kind":"{kind}","#);
    let body = format!(
        "{{{}{}",
        " ".repeat(tag.len() - 1),
        line.strip_prefix(&tag)?
    );
    match kind {
        "change" => parse_json::<ChangeRecord>(bundle, &body).err(),
        "checkpoint" => parse_json::<CheckpointRecord>(bundle, &body).err(),
        _ => None,
    }
}

/// The bundles under `state/journal`, in index order, a closed `.gz` over an uncompressed one.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn list_bundles(pack: &Path) -> Result<Vec<(String, PathBuf)>, Error> {
    let dir = pack.join("state/journal");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(&dir).map_err(|_| {
        Error::new(
            &dir,
            Reason::StoreIo,
            "the journal directory could not be read",
        )
    })?;
    let mut by_index: BTreeMap<u32, (String, PathBuf)> = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|_| {
            Error::new(
                &dir,
                Reason::StoreIo,
                "the journal directory could not be read",
            )
        })?;
        let bundle = entry.file_name();
        let bundle = bundle.to_string_lossy().into_owned();
        let Some(index) = parse_bundle_index(&bundle) else {
            continue;
        };
        let replace = match by_index.get(&index) {
            Some((have, _)) => bundle.ends_with(".gz") || !have.ends_with(".gz"),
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
        .strip_suffix(".jsonl.gz")
        .or_else(|| rest.strip_suffix(".jsonl"))?;
    if digits.len() != 4 || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn find_last_line(text: &str) -> Option<&str> {
    let complete = trim_torn_end(text);
    complete.lines().rev().find(|line| !line.is_empty())
}

fn check_line_chain(bundle: &str, line: &str) -> Result<String, Error> {
    let entry = parse_line(bundle, line)?;
    check_record_chain(bundle, &entry)?;
    Ok(entry.chain().to_string())
}

fn check_record_chain(bundle: &str, entry: &records::Record) -> Result<(), Error> {
    if entry.chain() != hash_record(entry) {
        return Err(Error::new(
            Path::new(bundle),
            Reason::JournalDiverged,
            "the chain hash does not cover this record",
        ));
    }
    Ok(())
}

fn trim_torn_end(text: &str) -> &str {
    if text.ends_with('\n') {
        text
    } else {
        match text.rfind('\n') {
            Some(at) => &text[..=at],
            None => "",
        }
    }
}

fn parse_complete(bundle: &str, text: &str) -> Result<Vec<records::Record>, Error> {
    let mut entries = Vec::new();
    for line in trim_torn_end(text).lines() {
        if line.is_empty() {
            continue;
        }
        entries.push(parse_line(bundle, line)?);
    }
    Ok(entries)
}

fn read_bundle(bundle: &str, path: &Path) -> Result<String, Error> {
    let mut bytes = fs::read(path).map_err(|_| {
        Error::new(
            path,
            Reason::StoreIo,
            "the journal bundle could not be read",
        )
    })?;
    let undecoded = || {
        Error::new(
            path,
            Reason::JournalDiverged,
            "the journal bundle could not be decoded",
        )
    };
    if bundle.ends_with(".gz") {
        bytes = gunzip_bytes(&bytes).map_err(|_| undecoded())?;
    }
    String::from_utf8(bytes).map_err(|_| undecoded())
}

/// Gzip `bytes` into memory. The commit path writes and flushes the bytes.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn gzip_bytes(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(bytes)?;
    enc.finish()
}

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn gunzip_bytes(bytes: &[u8]) -> Result<Vec<u8>, Reason> {
    let mut out = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|_| Reason::Schema)?;
    Ok(out)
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
    fn a_committed_record_chains_to_the_one_before_it() {
        let round = include_str!("../fixtures/round.jsonl");
        let entry = parse_line("round.jsonl", round.trim_end()).unwrap();
        let prev = compute_blake2s_tagged(b"base");
        let line = commit(&entry, &prev);
        let again = parse_line("bundle-0000.jsonl", line.trim_end()).unwrap();
        assert_eq!(again.prev(), prev);
        assert_eq!(again.chain(), hash_record(&again));
        let next = commit(&entry, again.chain());
        let next_entry = parse_line("bundle-0000.jsonl", next.trim_end()).unwrap();
        assert_eq!(next_entry.prev(), again.chain());
        assert_ne!(next_entry.chain(), again.chain());
    }

    #[test]
    fn old_unknown_and_torn_records_and_an_old_latest_checkpoint_ref_are_refused() {
        for old in [
            r#"{"round_index":1,"rules_rev":7,"state_rev_before":0}"#,
            r#"{"kind":"round","round_index":1,"rules_rev":7,"state_rev_before":0}"#,
        ] {
            assert_eq!(
                parse_line("bundle-0000.jsonl", old).unwrap_err().reason,
                Reason::RulesRevMismatch
            );
        }
        let unknown = format!(
            r#"{{"kind":"tick","rules_rev":{}}}"#,
            super::super::RULES_REV
        );
        let refused = parse_line("bundle-0000.jsonl", &unknown).unwrap_err();
        assert_eq!(refused.reason, Reason::JournalDiverged);
        assert!(refused.detail.contains("tick"), "{}", refused.detail);
        let broken = r#"{"kind":"checkpoint","round_index":"x","state_rev":1,"state_hash":""}"#;
        let refused = parse_line("bundle-0000.jsonl", broken).unwrap_err();
        assert_eq!(refused.reason, Reason::JournalDiverged);
        assert!(refused.detail.contains("round_index"), "{}", refused.detail);
        for torn in ["garbage", r#"{"kind":"change","state_re"#] {
            let refused = parse_line("bundle-0000.jsonl", torn).unwrap_err();
            assert_eq!(refused.reason, Reason::JournalDiverged, "{torn}");
        }
        let pack = crate::testing::copy_pack("docks", "old-latest-checkpoint-ref");
        let path = pack.join(LATEST_CHECKPOINT_REF);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"state_rev":1,"round_index":1,"state_hash":"","chain":""}"#,
        )
        .unwrap();
        assert_eq!(
            read_latest_checkpoint_ref(&pack).unwrap_err().reason,
            Reason::RulesRevMismatch
        );
        let _ = fs::remove_dir_all(&pack);
    }

    #[test]
    fn golden_round_and_migrate_round_trip() {
        let round = include_str!("../fixtures/round.jsonl");
        let parsed = parse_line("round.jsonl", round.trim_end()).unwrap();
        assert_eq!(emit_record(&parsed), round);
        let records::Record::Change(line) = parsed else {
            panic!("not a change line");
        };
        assert!(line.rounds[0].effects.iter().any(|effect| {
            matches!(
                effect.kind,
                crate::rules::effect::Kind::Move {
                    arrived_at: Some(1082),
                    ..
                }
            )
        }));

        let migrate = include_str!("../fixtures/migrate.json");
        let parsed = parse_line("migrate.json", migrate.trim_end()).unwrap();
        assert_eq!(emit_record(&parsed), migrate);
    }

    #[test]
    fn a_meter_write_or_source_the_engine_never_wrote_is_refused() {
        let written = include_str!("../fixtures/round.jsonl").trim_end();
        let offset = r#""write":"offset","delta":-3"#;
        for (word, from, to) in [
            ("base", offset, r#""write":"base","delta":-3"#),
            ("max", offset, r#""write":"offset","delta":-3,"max":3"#),
            ("clear_offset", offset, r#""write":"clear_offset""#),
            ("system", r#""source":"player""#, r#""source":"system""#),
            ("cc", r#""to":["wren"]"#, r#""cc":["wren"]"#),
        ] {
            let refused = parse_line("round.jsonl", &written.replacen(from, to, 1)).unwrap_err();
            assert_eq!(refused.reason, Reason::JournalDiverged);
            assert!(
                refused.detail.contains(&format!("`{word}`")),
                "{}",
                refused.detail
            );
        }
    }
}
