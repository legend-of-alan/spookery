//! A journal line as a bundle stores it, and the frames of the live bundle.
//!
//! A line keeps only what a reader cannot derive. Each line's `state_rev` and `round_index`
//! follow from the line before it, so the first line of a bundle states where the bundle starts,
//! and every later line adds its rounds. A round keeps its intents, and its presence and time only
//! where they differ from the round before it in the bundle. What a round showed is kept as a
//! hash. The chain hash of each line is derived, never stored, from the chain a bundle starts at.
//!
//! The live bundle is a run of frames, one per line: the length, then the line's state check,
//! then the line deflated against the bundle text before it. A closed bundle is the gzip of its
//! lines, without their checks, as the checkpoint that ends it proves them.

use std::io::Write as _;

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use serde::{Deserialize, Serialize};

use crate::intent::Intent;
use crate::pack_defs::entity::ActorId;
use crate::store::records::{ChangeRecord, CheckpointRecord, Record, RoundRecord};
use crate::store::rows::{Entries, Rows};
use crate::Reason;

/// Where a bundle has come to: the line after it starts at this `state_rev`, `round_index` and
/// chain, and its first round compares its presence and time with these.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub(crate) rules_rev: u64,
    pub(crate) state_rev: u64,
    pub(crate) round_index: u64,
    pub(crate) chain: String,
    presence_players: u32,
    actors_present: Vec<ActorId>,
    last_round_at: String,
    has_line: bool,
}

impl Cursor {
    /// A bundle with no line yet, which starts at `state_rev`, `round_index` and `chain`.
    pub(crate) fn new(rules_rev: u64, state_rev: u64, round_index: u64, chain: &str) -> Self {
        Self {
            rules_rev,
            state_rev,
            round_index,
            chain: chain.to_string(),
            ..Self::default()
        }
    }

    /// A bundle whose line has not been read yet: it states where it starts.
    pub(crate) fn unread() -> Self {
        Self::default()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    rules_rev: u64,
    state_rev: u64,
    round_index: u64,
    chain: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredCheckpoint {
    round_index: u64,
    state_rev: u64,
    state_hash: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredRound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    presence_players: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    actors_present: Option<Vec<ActorId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_round_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    intents: Vec<Intent>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fast_forward: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    shown: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<Start>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checkpoint: Option<StoredCheckpoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rounds: Vec<StoredRound>,
    #[serde(default, skip_serializing_if = "Rows::is_empty")]
    rows: Rows,
    #[serde(default, skip_serializing_if = "Entries::is_empty")]
    entries: Entries,
}

/// The stored text of `record`, without a newline, after the line `cursor` has come to. It
/// moves `cursor` past it. A record that does not follow `cursor` is `SCHEMA`.
pub(crate) fn encode(record: &Record, cursor: &mut Cursor) -> Result<String, Reason> {
    let start = (!cursor.has_line).then(|| Start {
        rules_rev: cursor.rules_rev,
        state_rev: cursor.state_rev,
        round_index: cursor.round_index,
        chain: cursor.chain.clone(),
    });
    let mut stored = Stored {
        start,
        ..Stored::default()
    };
    match record {
        Record::Checkpoint(checkpoint) => {
            if checkpoint.state_rev != cursor.state_rev
                || checkpoint.round_index != cursor.round_index
            {
                return Err(Reason::Schema);
            }
            stored.checkpoint = Some(StoredCheckpoint {
                round_index: checkpoint.round_index,
                state_rev: checkpoint.state_rev,
                state_hash: checkpoint.state_hash.clone(),
            });
        }
        Record::Change(line) => {
            if line.state_rev_before != cursor.state_rev || line.rules_rev != cursor.rules_rev {
                return Err(Reason::Schema);
            }
            let mut next = cursor.clone();
            for round in &line.rounds {
                if round.round_index != next.round_index + 1 {
                    return Err(Reason::Schema);
                }
                next.round_index = round.round_index;
                stored.rounds.push(encode_round(round, &mut next));
            }
            stored.rows = line.rows.clone();
            for (key, derived) in derive_header(cursor, line.rounds.len()) {
                if stored.rows.get(key) == Some(&serde_json::Value::from(derived)) {
                    stored.rows.remove(key);
                }
            }
            stored.entries = line.entries.clone();
            *cursor = Cursor {
                state_rev: line.state_rev_after,
                ..next
            };
        }
    }
    let text = serde_json::to_string(&stored).map_err(|_| Reason::Schema)?;
    cursor.has_line = true;
    cursor.chain = hash_chain(&cursor.chain, &text);
    Ok(text)
}

/// Why a stored line does not read.
#[derive(Debug)]
pub(crate) enum DecodeError {
    /// The bundle was written by other engine rules.
    RulesRev,
    /// What does not fit.
    Diverged(String),
}

impl From<String> for DecodeError {
    fn from(detail: String) -> Self {
        Self::Diverged(detail)
    }
}

impl From<&str> for DecodeError {
    fn from(detail: &str) -> Self {
        Self::Diverged(detail.to_string())
    }
}

/// The record `text` stores, after the line `cursor` has come to, with its chain hashes filled.
/// It moves `cursor` past it.
pub(crate) fn decode(text: &str, cursor: &mut Cursor) -> Result<Record, DecodeError> {
    let mut de = serde_json::Deserializer::from_str(text);
    let stored: Stored = match serde_path_to_error::deserialize(&mut de) {
        Ok(stored) => stored,
        Err(_) if is_other_rules_rev(text) => return Err(DecodeError::RulesRev),
        Err(err) => return Err(err.to_string().into()),
    };
    open_bundle(stored.start, cursor)?;
    let prev = cursor.chain.clone();
    let chain = hash_chain(&prev, text);
    let record = match stored.checkpoint {
        Some(checkpoint) => {
            let is_empty = stored.rounds.is_empty() && stored.rows.is_empty();
            if !is_empty || !stored.entries.is_empty() {
                return Err("checkpoint: a checkpoint line holds nothing else".into());
            }
            if checkpoint.state_rev != cursor.state_rev
                || checkpoint.round_index != cursor.round_index
            {
                return Err("checkpoint: it does not stamp the line before it".into());
            }
            Record::Checkpoint(CheckpointRecord {
                round_index: checkpoint.round_index,
                state_rev: checkpoint.state_rev,
                state_hash: checkpoint.state_hash,
                prev: prev.clone(),
                chain: chain.clone(),
            })
        }
        None => {
            let mut next = cursor.clone();
            let mut rounds = Vec::with_capacity(stored.rounds.len());
            for round in stored.rounds {
                next.round_index += 1;
                rounds.push(decode_round(round, &mut next));
            }
            let mut rows = stored.rows;
            for (key, derived) in derive_header(cursor, rounds.len()) {
                rows.entry(key.to_string()).or_insert(derived.into());
            }
            let state_rev_after = rows.get("state_rev").and_then(serde_json::Value::as_u64);
            let state_rev_after = state_rev_after.ok_or("rows.state_rev: not a number")?;
            if let Some(round_index) = rows.get("round_index") {
                next.round_index = round_index
                    .as_u64()
                    .ok_or("rows.round_index: not a number")?;
            }
            let line = ChangeRecord {
                rules_rev: cursor.rules_rev,
                state_rev_before: cursor.state_rev,
                state_rev_after,
                rounds,
                rows,
                entries: stored.entries,
                prev: prev.clone(),
                chain: chain.clone(),
                ..ChangeRecord::default()
            };
            *cursor = Cursor {
                state_rev: state_rev_after,
                ..next
            };
            Record::Change(line)
        }
    };
    cursor.has_line = true;
    cursor.chain = chain;
    Ok(record)
}

/// Whether `text` is a line other engine rules wrote, which states a `rules_rev` this one refuses.
fn is_other_rules_rev(text: &str) -> bool {
    #[derive(Deserialize)]
    struct Probe {
        rules_rev: Option<u64>,
        start: Option<ProbeStart>,
    }
    #[derive(Deserialize)]
    struct ProbeStart {
        rules_rev: Option<u64>,
    }
    let Ok(probe) = serde_json::from_str::<Probe>(text) else {
        return false;
    };
    let rules_rev = probe
        .rules_rev
        .or(probe.start.and_then(|start| start.rules_rev));
    rules_rev.is_some_and(|rev| crate::store::check_rules_rev(rev).is_err())
}

/// Start `cursor` at `start` when it has read no line, which only a bundle's first line states.
fn open_bundle(start: Option<Start>, cursor: &mut Cursor) -> Result<(), DecodeError> {
    match (start, cursor.has_line) {
        (Some(start), false) => {
            if crate::store::check_rules_rev(start.rules_rev).is_err() {
                return Err(DecodeError::RulesRev);
            }
            *cursor = Cursor::new(
                start.rules_rev,
                start.state_rev,
                start.round_index,
                &start.chain,
            );
            Ok(())
        }
        (None, true) => Ok(()),
        (Some(_), true) => Err("start: only the first line of a bundle starts it".into()),
        (None, false) => Err("start: the first line of a bundle must state its start".into()),
    }
}

/// Whether the stored line `text` is a checkpoint, read without its other fields.
pub(crate) fn is_checkpoint(text: &str) -> bool {
    #[derive(Deserialize)]
    struct Probe {
        checkpoint: Option<serde::de::IgnoredAny>,
    }
    serde_json::from_str::<Probe>(text).is_ok_and(|probe| probe.checkpoint.is_some())
}

/// Move `cursor` past the stored line `text` as `decode` does, reading only what the cursor
/// keeps: the start, the presence and time of each round, and the header rows.
pub(crate) fn skim(text: &str, cursor: &mut Cursor) -> Result<(), DecodeError> {
    #[derive(Deserialize)]
    struct Skimmed {
        start: Option<Start>,
        checkpoint: Option<serde::de::IgnoredAny>,
        #[serde(default)]
        rounds: Vec<SkimmedRound>,
        #[serde(default)]
        rows: SkimmedRows,
    }
    #[derive(Deserialize)]
    struct SkimmedRound {
        presence_players: Option<u32>,
        actors_present: Option<Vec<ActorId>>,
        last_round_at: Option<String>,
    }
    #[derive(Default, Deserialize)]
    struct SkimmedRows {
        state_rev: Option<u64>,
        round_index: Option<u64>,
    }
    let skimmed: Skimmed = match serde_json::from_str(text) {
        Ok(skimmed) => skimmed,
        Err(_) if is_other_rules_rev(text) => return Err(DecodeError::RulesRev),
        Err(err) => return Err(err.to_string().into()),
    };
    open_bundle(skimmed.start, cursor)?;
    let chain = hash_chain(&cursor.chain, text);
    if skimmed.checkpoint.is_none() {
        let mut next = cursor.clone();
        let rounds = skimmed.rounds.len() as u64;
        for round in skimmed.rounds {
            next.round_index += 1;
            decode_round(
                StoredRound {
                    presence_players: round.presence_players,
                    actors_present: round.actors_present,
                    last_round_at: round.last_round_at,
                    ..StoredRound::default()
                },
                &mut next,
            );
        }
        if let Some(round_index) = skimmed.rows.round_index {
            next.round_index = round_index;
        }
        let state_rev = skimmed.rows.state_rev;
        next.state_rev = state_rev.unwrap_or(cursor.state_rev + rounds.max(1));
        *cursor = next;
    }
    cursor.has_line = true;
    cursor.chain = chain;
    Ok(())
}

/// The header rows a line with `rounds` rounds after `cursor` writes, which its text leaves out
/// when it holds them: `state_rev` one past the line before per round, or one for a migrate, and
/// `round_index` past each round.
fn derive_header(cursor: &Cursor, rounds: usize) -> Vec<(&'static str, u64)> {
    let rounds = rounds as u64;
    let mut derived = vec![("state_rev", cursor.state_rev + rounds.max(1))];
    if rounds > 0 {
        derived.push(("round_index", cursor.round_index + rounds));
    }
    derived
}

fn encode_round(round: &RoundRecord, cursor: &mut Cursor) -> StoredRound {
    let mut stored = StoredRound {
        intents: round.intents.clone(),
        fast_forward: round.fast_forward,
        shown: round.shown.clone(),
        ..StoredRound::default()
    };
    if round.presence_players != cursor.presence_players {
        stored.presence_players = Some(round.presence_players);
        cursor.presence_players = round.presence_players;
    }
    if round.actors_present != cursor.actors_present {
        stored.actors_present = Some(round.actors_present.clone());
        cursor.actors_present.clone_from(&round.actors_present);
    }
    if round.last_round_at != cursor.last_round_at {
        stored.last_round_at = Some(round.last_round_at.clone());
        cursor.last_round_at.clone_from(&round.last_round_at);
    }
    stored
}

fn decode_round(stored: StoredRound, cursor: &mut Cursor) -> RoundRecord {
    if let Some(players) = stored.presence_players {
        cursor.presence_players = players;
    }
    if let Some(actors) = stored.actors_present {
        cursor.actors_present = actors;
    }
    if let Some(at) = stored.last_round_at {
        cursor.last_round_at = at;
    }
    RoundRecord {
        round_index: cursor.round_index,
        presence_players: cursor.presence_players,
        actors_present: cursor.actors_present.clone(),
        last_round_at: cursor.last_round_at.clone(),
        intents: stored.intents,
        fast_forward: stored.fast_forward,
        shown: stored.shown,
        ..RoundRecord::default()
    }
}

/// The cursor before the line `text`, which starts a bundle.
#[cfg(feature = "testing")]
pub(crate) fn read_start(text: &str) -> Option<Cursor> {
    let start = serde_json::from_str::<Stored>(text).ok()?.start?;
    Some(Cursor::new(
        start.rules_rev,
        start.state_rev,
        start.round_index,
        &start.chain,
    ))
}

/// Blake2s of `prev` and the line's stored text.
pub(crate) fn hash_chain(prev: &str, text: &str) -> String {
    let mut bytes = Vec::with_capacity(prev.len() + 1 + text.len());
    bytes.extend(prev.as_bytes());
    bytes.push(0);
    bytes.extend(text.as_bytes());
    crate::hash::compute_blake2s_tagged(&bytes)
}

/// The state check a live line stores: the first 8 bytes of the Blake2s of its chain and the
/// save's hash once it is put in, as 16 hex digits.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn compute_check(chain: &str, state_hash: &str) -> String {
    let bytes = [chain.as_bytes(), &[0], state_hash.as_bytes()].concat();
    crate::store::records::compute_short_hash(&bytes)
}

/// Text every live bundle deflates against before its own, so its first line is short too.
const SEED: &[u8] = br#"{"start":{"rules_rev":39,"state_rev":0,"round_index":0,"chain":"blake2s:"},"rounds":[{"presence_players":1,"actors_present":[],"last_round_at":"2026-01-01T00:00:00Z","intents":[{"id":"","round_index":0,"actor":"","source":"player","verb":"","target":{},"args":{},"rationale_code":""}],"fast_forward":true,"shown":""}],"rows":{"acts.":{"last_act_round":0,"idle_acts_this_window":0,"live_acts_this_window":0},"state_rev":0,"world_time":0},"entries":{"notes.world":{}}}
{"checkpoint":{"round_index":0,"state_rev":0,"state_hash":"blake2s:"}}
"#;

/// How much of the text before a frame it deflates against: deflate's whole window.
const WINDOW: usize = 32 * 1024;

/// The frame of `line`, which ends with a newline, with its state check `check`, deflated
/// against `before`, the bundle text ahead of it. Its length's low bit marks a checkpoint, so the
/// bundle's end reads without inflating it.
pub(crate) fn encode_frame(before: &[u8], line: &[u8], check: &str) -> Result<Vec<u8>, Reason> {
    let check = parse_check(check).ok_or(Reason::Schema)?;
    let mut deflate = Compress::new(Compression::new(6), false);
    deflate
        .set_dictionary(&build_dictionary(before))
        .map_err(|_| Reason::Schema)?;
    let mut data = Vec::with_capacity(line.len() + 64);
    loop {
        let read = deflate.total_in() as usize;
        let status = deflate
            .compress_vec(&line[read..], &mut data, FlushCompress::Finish)
            .map_err(|_| Reason::Schema)?;
        if status == Status::StreamEnd {
            break;
        }
        data.reserve(data.capacity().max(64));
    }
    let mut frame = Vec::with_capacity(data.len() + 12);
    let len = (check.len() + data.len()) as u64;
    write_varint(&mut frame, len << 1 | u64::from(is_checkpoint_bytes(line)));
    frame.extend(check);
    frame.write_all(&data).map_err(|_| Reason::Schema)?;
    Ok(frame)
}

/// The lines of a live bundle's `bytes`, each with its newline and its state check, and the length
/// of the frames that are whole. A torn last frame is left out. `Err` says which frame does not
/// read.
pub(crate) fn decode_frames(bytes: &[u8]) -> Result<(Vec<(String, String)>, usize), String> {
    let (mut lines, mut text, mut at) = (Vec::new(), Vec::new(), 0usize);
    let mut inflater = Decompress::new(false);
    while at < bytes.len() {
        let Some((mark, header)) = read_varint(&bytes[at..]) else {
            break;
        };
        let len = mark >> 1;
        let end = at.saturating_add(header).saturating_add(len as usize);
        if end > bytes.len() || len < 8 {
            break;
        }
        let payload = &bytes[at + header..end];
        let check: String = payload[..8]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let line = inflate(&mut inflater, &build_dictionary(&text), &payload[8..])
            .ok_or_else(|| format!("frame {}: it does not inflate", lines.len() + 1))?;
        let is_line = line.ends_with(b"\n") && !line[..line.len() - 1].contains(&b'\n');
        let line = String::from_utf8(line)
            .ok()
            .filter(|_| is_line)
            .ok_or_else(|| format!("frame {}: it is not one line", lines.len() + 1))?;
        if (mark & 1 == 1) != is_checkpoint(&line) {
            return Err(format!(
                "frame {}: its checkpoint mark is wrong",
                lines.len() + 1
            ));
        }
        text.extend(line.as_bytes());
        lines.push((line, check));
        at = end;
    }
    Ok((lines, at))
}

/// Whether the last whole frame of a live bundle's `bytes` is marked a checkpoint.
pub(crate) fn ends_with_checkpoint(bytes: &[u8]) -> bool {
    let (mut at, mut last) = (0usize, false);
    while let Some((mark, header)) = bytes.get(at..).and_then(read_varint) {
        let end = at
            .saturating_add(header)
            .saturating_add((mark >> 1) as usize);
        if end > bytes.len() || mark >> 1 < 8 {
            break;
        }
        last = mark & 1 == 1;
        at = end;
    }
    last
}

fn is_checkpoint_bytes(line: &[u8]) -> bool {
    std::str::from_utf8(line).is_ok_and(is_checkpoint)
}

/// The last `WINDOW` bytes of the seed and then `before`.
fn build_dictionary(before: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    if before.len() >= WINDOW {
        return before[before.len() - WINDOW..].into();
    }
    let seed = &SEED[SEED.len().saturating_sub(WINDOW - before.len())..];
    [seed, before].concat().into()
}

fn inflate(inflater: &mut Decompress, dictionary: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    inflater.reset(false);
    inflater.set_dictionary(dictionary).ok()?;
    let mut out = Vec::with_capacity(data.len() * 8 + 64);
    loop {
        let read = inflater.total_in() as usize;
        let status = inflater
            .decompress_vec(&data[read..], &mut out, FlushDecompress::Finish)
            .ok()?;
        match status {
            Status::StreamEnd => return Some(out),
            _ if out.len() == out.capacity() => out.reserve(out.capacity()),
            _ => return None,
        }
    }
}

fn parse_check(check: &str) -> Option<[u8; 8]> {
    let mut bytes = [0u8; 8];
    if check.len() != 16 {
        return None;
    }
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(check.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(bytes)
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// The value and the bytes it took. `None` when `bytes` ends inside it.
fn read_varint(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for (index, byte) in bytes.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7f) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, index + 1));
        }
    }
    None
}
