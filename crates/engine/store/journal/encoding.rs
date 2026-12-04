//! A journal line as a bundle stores it.
//!
//! A line keeps only what a reader cannot derive. Each line's `state_rev` and `round_index`
//! follow from the line before it, so the first line of a bundle states where the bundle starts,
//! and every later line adds its rounds. A round keeps its intents, and its presence and time only
//! where they differ from the round before it in the bundle. What a round showed is kept as a
//! hash. The chain hash of each line is derived, never stored, from the chain a bundle starts at.

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};

use crate::game::pack_defs::entity::ActorId;
use crate::intent::Intent;
use crate::store::journal::line;
use crate::store::save::diff::{self, Rows};
use crate::Reason;

/// Where a bundle has come to: the line after it starts at this `state_rev`, `round_index` and
/// chain, and its first round compares its presence and time with these. The default position is
/// before a bundle whose first line has not been read yet: that line states where it starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Position {
    pub(crate) state_rev: u64,
    pub(crate) round_index: u64,
    pub(crate) chain: String,
    presence_players: u32,
    actors_present: Vec<ActorId>,
    last_round_at: String,
    has_line: bool,
}

impl Position {
    /// A bundle with no line yet, which starts at `state_rev`, `round_index` and `chain`.
    pub(crate) fn new(state_rev: u64, round_index: u64, chain: &str) -> Self {
        Self {
            state_rev,
            round_index,
            chain: chain.to_string(),
            ..Self::default()
        }
    }

    /// The line at 0-based `at` of a bundle, which follows this position, as a reader names it:
    /// its number, and the `state_rev` and round the bundle had come to before it.
    pub(crate) fn name_line(&self, at: usize) -> String {
        if self.has_line {
            let (state_rev, round_index) = (self.state_rev, self.round_index);
            format!(
                "line {} after state_rev {state_rev} round {round_index}",
                at + 1
            )
        } else {
            format!("line {}", at + 1)
        }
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

#[derive(Default, Serialize)]
struct EncodedRound {
    #[serde(skip_serializing_if = "Option::is_none")]
    presence_players: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    actors_present: Option<Vec<ActorId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_round_at: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    intents: Vec<Intent>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    fast_forward: bool,
    #[serde(skip_serializing_if = "String::is_empty", rename = "shown")]
    shown_hash: String,
}

#[derive(Default, Serialize)]
struct EncodedLine {
    #[serde(skip_serializing_if = "Option::is_none")]
    start: Option<Start>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkpoint: Option<StoredCheckpoint>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rounds: Vec<EncodedRound>,
    #[serde(skip_serializing_if = "Rows::is_empty")]
    rows: Rows,
    #[serde(skip_serializing_if = "diff::Entries::is_empty")]
    entries: diff::Entries,
}

/// How much of a stored line a read builds. Each depth reads the same fields and moves the
/// position the same way. `FullDepth` builds the rows, entries and intents too, and `HeaderDepth`
/// only the header rows the position needs.
trait Depth {
    type Rows: DeserializeOwned + Default;
    type Entries: DeserializeOwned + Default;
    type Intents: DeserializeOwned + Default;
    fn into_rows(rows: Self::Rows) -> Rows;
    fn into_entries(entries: Self::Entries) -> diff::Entries;
    fn into_intents(intents: Self::Intents) -> Vec<Intent>;
}

/// Every field of a line, for replay and verification.
struct FullDepth;

impl Depth for FullDepth {
    type Rows = Rows;
    type Entries = diff::Entries;
    type Intents = Vec<Intent>;
    fn into_rows(rows: Rows) -> Rows {
        rows
    }
    fn into_entries(entries: diff::Entries) -> diff::Entries {
        entries
    }
    fn into_intents(intents: Vec<Intent>) -> Vec<Intent> {
        intents
    }
}

/// Only what the position keeps, for the writer that appends to the open bundle.
struct HeaderDepth;

/// The header rows of a line's rows, the others left unread.
#[derive(Default, Deserialize)]
struct HeaderRows {
    state_rev: Option<serde_json::Value>,
    round_index: Option<serde_json::Value>,
}

impl Depth for HeaderDepth {
    type Rows = HeaderRows;
    type Entries = IgnoredAny;
    type Intents = IgnoredAny;
    fn into_rows(rows: HeaderRows) -> Rows {
        let header = [
            ("state_rev", rows.state_rev),
            ("round_index", rows.round_index),
        ];
        (header.into_iter())
            .filter_map(|(key, value)| Some((key.to_string(), value?)))
            .collect()
    }
    fn into_entries(_: IgnoredAny) -> diff::Entries {
        diff::Entries::new()
    }
    fn into_intents(_: IgnoredAny) -> Vec<Intent> {
        Vec::new()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound = "")]
struct DecodedRound<D: Depth> {
    presence_players: Option<u32>,
    actors_present: Option<Vec<ActorId>>,
    last_round_at: Option<String>,
    #[serde(default)]
    intents: D::Intents,
    #[serde(default)]
    fast_forward: bool,
    #[serde(default, rename = "shown")]
    shown_hash: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound = "")]
struct DecodedLine<D: Depth> {
    start: Option<Start>,
    checkpoint: Option<StoredCheckpoint>,
    #[serde(default)]
    rounds: Vec<DecodedRound<D>>,
    #[serde(default)]
    rows: D::Rows,
    #[serde(default)]
    entries: D::Entries,
}

/// The stored text of `line`, without a newline, after the one `position` has come to. It moves
/// `position` past it. A line that does not follow `position` is `SCHEMA`.
pub(crate) fn encode(line: &line::Line, position: &mut Position) -> Result<String, Reason> {
    let start = (!position.has_line).then(|| Start {
        rules_rev: crate::store::save::RULES_REV,
        state_rev: position.state_rev,
        round_index: position.round_index,
        chain: position.chain.clone(),
    });
    let mut stored = EncodedLine {
        start,
        ..EncodedLine::default()
    };
    match line {
        line::Line::Checkpoint(checkpoint) => {
            if checkpoint.state_rev != position.state_rev
                || checkpoint.round_index != position.round_index
            {
                return Err(Reason::Schema);
            }
            stored.checkpoint = Some(StoredCheckpoint {
                round_index: checkpoint.round_index,
                state_rev: checkpoint.state_rev,
                state_hash: checkpoint.state_hash.clone(),
            });
        }
        line::Line::Change(change) => {
            if change.state_rev_before != position.state_rev {
                return Err(Reason::Schema);
            }
            let mut next = position.clone();
            for round in &change.rounds {
                if round.round_index != next.round_index + 1 {
                    return Err(Reason::Schema);
                }
                next.round_index = round.round_index;
                stored.rounds.push(encode_round(round, &mut next));
            }
            stored.rows = change.diff.rows.clone();
            for (key, derived) in derive_header(position, change.rounds.len()) {
                if stored.rows.get(key) == Some(&serde_json::Value::from(derived)) {
                    stored.rows.remove(key);
                }
            }
            stored.entries = change.diff.entries.clone();
            *position = Position {
                state_rev: change.state_rev_after,
                ..next
            };
        }
    }
    let text = serde_json::to_string(&stored).map_err(|_| Reason::Schema)?;
    position.has_line = true;
    position.chain = hash_chain(&position.chain, &text);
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

/// The line `text` stores, after the one `position` has come to, with its chain hashes filled.
/// It moves `position` past it. On `Err`, `position` still names the line, as `Position::name_line`
/// does.
pub(crate) fn decode(text: &str, position: &mut Position) -> Result<line::Line, DecodeError> {
    read::<FullDepth>(text, position)
}

/// The error of `text`, a line that does not read as `DecodedLine<D>`, with the path to the field
/// it stops at. It reads the line again only to find that path, so a line that reads pays nothing.
fn name_field_error<D: Depth>(text: &str, err: serde_json::Error) -> String {
    let mut de = serde_json::Deserializer::from_str(text);
    match serde_path_to_error::deserialize::<_, DecodedLine<D>>(&mut de) {
        Err(err) => err.to_string(),
        Ok(_) => err.to_string(),
    }
}

/// Move `position` past the stored line `text` as `decode` does, building only the header rows of
/// its line.
pub(crate) fn advance(text: &str, position: &mut Position) -> Result<(), DecodeError> {
    read::<HeaderDepth>(text, position).map(drop)
}

/// The line `text` stores to depth `D`, after the one `position` has come to. It moves `position`
/// past it.
fn read<D: Depth>(text: &str, position: &mut Position) -> Result<line::Line, DecodeError> {
    if !position.has_line && is_other_rules_rev(text) {
        return Err(DecodeError::RulesRev);
    }
    let stored: DecodedLine<D> = match serde_json::from_str(text) {
        Ok(stored) => stored,
        Err(err) => return Err(name_field_error::<D>(text, err).into()),
    };
    start_bundle(stored.start, position)?;
    let prev = position.chain.clone();
    let chain = hash_chain(&prev, text);
    let line = match stored.checkpoint {
        Some(checkpoint) => {
            let (rows, entries) = (D::into_rows(stored.rows), D::into_entries(stored.entries));
            let is_empty = stored.rounds.is_empty() && rows.is_empty();
            if !is_empty || !entries.is_empty() {
                return Err("checkpoint: a checkpoint line holds nothing else".into());
            }
            if checkpoint.state_rev != position.state_rev
                || checkpoint.round_index != position.round_index
            {
                return Err("checkpoint: it does not stamp the line before it".into());
            }
            line::Line::Checkpoint(line::Checkpoint {
                round_index: checkpoint.round_index,
                state_rev: checkpoint.state_rev,
                state_hash: checkpoint.state_hash,
                prev: prev.clone(),
                chain: chain.clone(),
            })
        }
        None => {
            let mut next = position.clone();
            let mut rounds = Vec::with_capacity(stored.rounds.len());
            for round in stored.rounds {
                next.round_index += 1;
                rounds.push(decode_round(round, &mut next));
            }
            let mut rows = D::into_rows(stored.rows);
            for (key, derived) in derive_header(position, rounds.len()) {
                rows.entry(key.to_string()).or_insert(derived.into());
            }
            let state_rev_after = rows.get("state_rev").and_then(serde_json::Value::as_u64);
            let state_rev_after = state_rev_after.ok_or("rows.state_rev: not a number")?;
            if let Some(round_index) = rows.get("round_index") {
                next.round_index = round_index
                    .as_u64()
                    .ok_or("rows.round_index: not a number")?;
            }
            let change = line::Change {
                state_rev_before: position.state_rev,
                state_rev_after,
                rounds,
                diff: diff::Diff {
                    rows,
                    entries: D::into_entries(stored.entries),
                },
                prev: prev.clone(),
                chain: chain.clone(),
                ..line::Change::default()
            };
            *position = Position {
                state_rev: state_rev_after,
                ..next
            };
            line::Line::Change(change)
        }
    };
    position.has_line = true;
    position.chain = chain;
    Ok(line)
}

/// Whether `text` is a bundle's first line that other engine rules wrote, which starts at a
/// `rules_rev` this one refuses.
fn is_other_rules_rev(text: &str) -> bool {
    #[derive(Deserialize)]
    struct Probe {
        start: ProbeStart,
    }
    #[derive(Deserialize)]
    struct ProbeStart {
        rules_rev: u64,
    }
    serde_json::from_str::<Probe>(text)
        .is_ok_and(|probe| crate::store::save::check_rules_rev(probe.start.rules_rev).is_err())
}

/// Start `position` at `start` when it has read no line, which only a bundle's first line states.
fn start_bundle(start: Option<Start>, position: &mut Position) -> Result<(), DecodeError> {
    match (start, position.has_line) {
        (Some(start), false) => {
            *position = Position::new(start.state_rev, start.round_index, &start.chain);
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

/// The header rows a line with `rounds` rounds after `position` writes, which its text leaves out
/// when it holds them: `state_rev` one past the line before per round, or one for a migrate, and
/// `round_index` past each round.
fn derive_header(position: &Position, rounds: usize) -> Vec<(&'static str, u64)> {
    let rounds = rounds as u64;
    let mut derived = vec![("state_rev", position.state_rev + rounds.max(1))];
    if rounds > 0 {
        derived.push(("round_index", position.round_index + rounds));
    }
    derived
}

fn encode_round(round: &line::Round, position: &mut Position) -> EncodedRound {
    let mut stored = EncodedRound {
        intents: round.intents.clone(),
        fast_forward: round.fast_forward,
        shown_hash: round.shown_hash.clone(),
        ..EncodedRound::default()
    };
    if round.presence_players != position.presence_players {
        stored.presence_players = Some(round.presence_players);
        position.presence_players = round.presence_players;
    }
    if round.actors_present != position.actors_present {
        stored.actors_present = Some(round.actors_present.clone());
        position.actors_present.clone_from(&round.actors_present);
    }
    if round.last_round_at != position.last_round_at {
        stored.last_round_at = Some(round.last_round_at.clone());
        position.last_round_at.clone_from(&round.last_round_at);
    }
    stored
}

fn decode_round<D: Depth>(stored: DecodedRound<D>, position: &mut Position) -> line::Round {
    if let Some(players) = stored.presence_players {
        position.presence_players = players;
    }
    if let Some(actors) = stored.actors_present {
        position.actors_present = actors;
    }
    if let Some(at) = stored.last_round_at {
        position.last_round_at = at;
    }
    line::Round {
        round_index: position.round_index,
        presence_players: position.presence_players,
        actors_present: position.actors_present.clone(),
        last_round_at: position.last_round_at.clone(),
        intents: D::into_intents(stored.intents),
        fast_forward: stored.fast_forward,
        shown_hash: stored.shown_hash,
        ..line::Round::default()
    }
}

/// The position before the line `text`, which starts a bundle.
#[cfg(feature = "testing")]
pub(crate) fn read_start(text: &str) -> Option<Position> {
    let start = serde_json::from_str::<DecodedLine<HeaderDepth>>(text)
        .ok()?
        .start?;
    Some(Position::new(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_golden_line_encodes_back_to_its_text_and_advances_to_where_decode_reaches() {
        for text in [
            include_str!("../../fixtures/round.jsonl"),
            include_str!("../../fixtures/migrate.json"),
        ] {
            let (mut decoded, mut header_only) = (Position::default(), Position::default());
            let mut encoded = read_start(text.lines().next().unwrap()).unwrap();
            for stored in text.lines() {
                let line = decode(stored, &mut decoded).unwrap();
                advance(stored, &mut header_only).unwrap();
                assert_eq!(header_only, decoded);
                assert_eq!(encode(&line, &mut encoded).unwrap(), stored);
            }
            assert_eq!(decoded, encoded);
        }
    }

    #[test]
    fn a_line_from_other_rules_or_out_of_place_in_its_bundle_is_refused() {
        let rev = crate::store::save::RULES_REV;
        let older = format!(
            r#"{{"start":{{"rules_rev":{},"state_rev":0,"round_index":0,"chain":""}}}}"#,
            rev - 1
        );
        let refused = decode(&older, &mut Position::default()).unwrap_err();
        assert!(matches!(refused, DecodeError::RulesRev), "{older}");
        let start =
            format!(r#""start":{{"rules_rev":{rev},"state_rev":0,"round_index":0,"chain":""}}"#);
        let stamp = r#""checkpoint":{"round_index":1,"state_rev":0,"state_hash":""}"#;
        for (stored, field) in [
            (r#"{"rounds":[{}]}"#.to_string(), "start"),
            (format!("{{{start},{stamp}}}"), "checkpoint"),
        ] {
            let Err(DecodeError::Diverged(detail)) = decode(&stored, &mut Position::default())
            else {
                panic!("{stored} read");
            };
            assert!(detail.starts_with(field), "{detail}");
        }
    }
}
