//! A journal line as a bundle stores it.
//!
//! A line keeps only what a reader cannot derive. Each line's `state_rev` and `round_index`
//! follow from the line before it, so the first line of a bundle states where the bundle starts,
//! and every later line adds its rounds. A round keeps its intents, how many empty ticks the journal
//! left out before it, and its presence and time only where they differ from the round before it in
//! the bundle. What a round showed is kept as a hash.

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};

use crate::game::pack_defs::entity::ActorId;
use crate::intent::Intent;
use crate::storage::journal::line;
use crate::storage::save::diff::{self, Rows};
use crate::Reason;

/// Where a bundle has come to: the line after it starts at this `state_rev` and `round_index`, and
/// its first round compares its presence and time with these. The default position is before a
/// bundle whose first line has not been read yet: that line states where it starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BundlePosition {
    pub(crate) state_rev: u64,
    pub(crate) round_index: u64,
    presence_players: u32,
    actors_present: Vec<ActorId>,
    last_round_at: String,
    has_line: bool,
}

impl BundlePosition {
    /// A bundle with no line yet, which starts at `state_rev` and `round_index`.
    pub(crate) fn new(state_rev: u64, round_index: u64) -> Self {
        Self {
            state_rev,
            round_index,
            ..Self::default()
        }
    }

    /// How an error shows the line at `line_index` of a bundle, which follows this position:
    /// its number, and the `state_rev` and round the bundle had come to before it.
    pub(crate) fn render_line(&self, line_index: usize) -> String {
        if self.has_line {
            let (state_rev, round_index) = (self.state_rev, self.round_index);
            format!(
                "line {} after state_rev {state_rev} round {round_index}",
                line_index + 1
            )
        } else {
            format!("line {}", line_index + 1)
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    rules_rev: u64,
    state_rev: u64,
    round_index: u64,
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
    #[serde(skip_serializing_if = "is_zero")]
    empty_tick_count_before: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    presence_players: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    actors_present: Option<Vec<ActorId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_round_at: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    intents: Vec<Intent>,
    #[serde(skip_serializing_if = "String::is_empty", rename = "shown")]
    shown_hash: String,
}

fn is_zero(count: &u64) -> bool {
    *count == 0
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
    #[serde(default)]
    empty_tick_count_before: u64,
    presence_players: Option<u32>,
    actors_present: Option<Vec<ActorId>>,
    last_round_at: Option<String>,
    #[serde(default)]
    intents: D::Intents,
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
pub(crate) fn encode(line: &line::Line, position: &mut BundlePosition) -> Result<String, Reason> {
    let start = (!position.has_line).then_some(Start {
        rules_rev: crate::storage::save::RULES_REV,
        state_rev: position.state_rev,
        round_index: position.round_index,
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
                stored.rounds.push(encode_round(round, &mut next)?);
            }
            stored.rows = change.diff.rows.clone();
            for (key, derived) in derive_header(position, &next, change.rounds.len()) {
                if stored.rows.get(key) == Some(&serde_json::Value::from(derived)) {
                    stored.rows.remove(key);
                }
            }
            stored.entries = change.diff.entries.clone();
            *position = BundlePosition {
                state_rev: change.state_rev_after,
                ..next
            };
        }
    }
    let text = serde_json::to_string(&stored).map_err(|_| Reason::Schema)?;
    position.has_line = true;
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

/// The line `text` stores, after the one `position` has come to. It moves `position` past it. On
/// `Err`, `position` stays before the line, so its `render_line` still renders it.
pub(crate) fn decode(text: &str, position: &mut BundlePosition) -> Result<line::Line, DecodeError> {
    read::<FullDepth>(text, position)
}

/// The error of `text`, a line that does not read as `DecodedLine<D>`, with the path to the field
/// it stops at. It reads the line again only to find that path, so a line that reads pays nothing.
fn render_field_error<D: Depth>(text: &str, err: serde_json::Error) -> String {
    let mut de = serde_json::Deserializer::from_str(text);
    match serde_path_to_error::deserialize::<_, DecodedLine<D>>(&mut de) {
        Err(field_error) => field_error.to_string(),
        Ok(_) => err.to_string(),
    }
}

/// Move `position` past the stored line `text` as `decode` does, building only the header rows of
/// its line.
pub(crate) fn advance(text: &str, position: &mut BundlePosition) -> Result<(), DecodeError> {
    read::<HeaderDepth>(text, position).map(drop)
}

/// The line `text` stores to depth `D`, after the one `position` has come to. It moves `position`
/// past it.
fn read<D: Depth>(text: &str, position: &mut BundlePosition) -> Result<line::Line, DecodeError> {
    if !position.has_line && is_other_rules_rev(text) {
        return Err(DecodeError::RulesRev);
    }
    let stored: DecodedLine<D> = match serde_json::from_str(text) {
        Ok(stored) => stored,
        Err(err) => return Err(render_field_error::<D>(text, err).into()),
    };
    start_bundle(stored.start, position)?;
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
            })
        }
        None => {
            let mut next = position.clone();
            let mut rounds = Vec::with_capacity(stored.rounds.len());
            for round in stored.rounds {
                rounds.push(decode_round(round, &mut next));
            }
            let mut rows = D::into_rows(stored.rows);
            for (key, derived) in derive_header(position, &next, rounds.len()) {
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
                ..line::Change::default()
            };
            *position = BundlePosition {
                state_rev: state_rev_after,
                ..next
            };
            line::Line::Change(change)
        }
    };
    position.has_line = true;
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
        .is_ok_and(|probe| crate::storage::save::check_rules_rev(probe.start.rules_rev).is_err())
}

/// Start `position` at `start` when it has read no line, which only a bundle's first line states.
fn start_bundle(start: Option<Start>, position: &mut BundlePosition) -> Result<(), DecodeError> {
    match (start, position.has_line) {
        (Some(start), false) => {
            *position = BundlePosition::new(start.state_rev, start.round_index);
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

/// The header rows a line with `round_count` rounds writes, from `position` to `next`, which its
/// text leaves out when it holds them: `state_rev` one past the line before per round, or one for a
/// migrate, and the `round_index` of its last round.
fn derive_header(
    position: &BundlePosition,
    next: &BundlePosition,
    round_count: usize,
) -> Vec<(&'static str, u64)> {
    let state_rev = position.state_rev + (round_count as u64).max(1);
    let mut derived = vec![("state_rev", state_rev)];
    if round_count > 0 {
        derived.push(("round_index", next.round_index));
    }
    derived
}

/// `round` as its line stores it after `position`, which moves to it. A round at or before
/// `position` is `SCHEMA`.
fn encode_round(
    round: &line::Round,
    position: &mut BundlePosition,
) -> Result<EncodedRound, Reason> {
    let round_index_step = round.round_index.checked_sub(position.round_index);
    let empty_tick_count_before = round_index_step.and_then(|step| step.checked_sub(1));
    position.round_index = round.round_index;
    let mut stored = EncodedRound {
        empty_tick_count_before: empty_tick_count_before.ok_or(Reason::Schema)?,
        intents: round.intents.clone(),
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
    Ok(stored)
}

fn decode_round<D: Depth>(stored: DecodedRound<D>, position: &mut BundlePosition) -> line::Round {
    let round_index_step = stored.empty_tick_count_before.saturating_add(1);
    position.round_index = position.round_index.saturating_add(round_index_step);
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
        shown_hash: stored.shown_hash,
        ..line::Round::default()
    }
}

/// The position before the line `text`, which starts a bundle.
#[cfg(feature = "testing")]
pub(crate) fn read_start(text: &str) -> Option<BundlePosition> {
    let start = serde_json::from_str::<DecodedLine<HeaderDepth>>(text)
        .ok()?
        .start?;
    Some(BundlePosition::new(start.state_rev, start.round_index))
}

/// The text hash of the stored line `text`: the first 16 hex digits of the Blake2s of the line
/// without its newline.
pub(crate) fn hash_text(text: &str) -> String {
    crate::hash::compute_blake2s_short_hex(text.trim_end().as_bytes())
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
            let (mut decoded, mut header_only) =
                (BundlePosition::default(), BundlePosition::default());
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
        let rev = crate::storage::save::RULES_REV;
        let older = format!(
            r#"{{"start":{{"rules_rev":{},"state_rev":0,"round_index":0}}}}"#,
            rev - 1
        );
        let refused = decode(&older, &mut BundlePosition::default()).unwrap_err();
        assert!(matches!(refused, DecodeError::RulesRev), "{older}");
        let start = format!(r#""start":{{"rules_rev":{rev},"state_rev":0,"round_index":0}}"#);
        let stamp = r#""checkpoint":{"round_index":1,"state_rev":0,"state_hash":""}"#;
        for (stored, field) in [
            (r#"{"rounds":[{}]}"#.to_string(), "start"),
            (format!("{{{start},{stamp}}}"), "checkpoint"),
        ] {
            let Err(DecodeError::Diverged(detail)) =
                decode(&stored, &mut BundlePosition::default())
            else {
                panic!("{stored} read");
            };
            assert!(detail.starts_with(field), "{detail}");
        }
    }
}
