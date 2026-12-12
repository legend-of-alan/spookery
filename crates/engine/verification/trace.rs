//! Print a span of past rounds as text, one event on each line of output: what each round was
//! given, what it showed when its rules play it again, and the rows its journal line changed.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;

use super::{rounds, stretch};
use crate::loader;
use crate::storage::bundle;
use crate::storage::journal::divergence::{self, Divergence};
use crate::storage::journal::line;
use crate::storage::lock;
use crate::storage::save;

/// What a trace gives to print: its lines of output in order, the first and last round they hold,
/// and the divergence that stopped the replay, if one did.
#[derive(Debug)]
pub struct Report {
    pub lines: Vec<String>,
    pub round_span: Option<(u64, u64)>,
    pub divergence: Option<Divergence>,
}

/// The rounds `from` through `to` of the pack at `pack`, widened to the whole journal lines that
/// hold them, a `to` past the tip ending at the tip. Each line of output starts
/// `r<round_index>@<state_rev>` and an event word: `round`, `intent`, `refusal`, `effect`, `dice`,
/// `step`, `row`, `entry` or `note`. Rounds since the last line that moved `pack_rev` are played
/// again when the pack files hash to it and load. Other rounds print their intents and a `note`
/// that says whether the pack changed after them or does not load.
/// `None` when the journal does not hold `from`, or `from` is after `to`. It reads the journal
/// under the read lock and plays the rounds after dropping it.
pub fn run(pack: &Path, from: u64, to: u64) -> Result<Option<Report>, divergence::Error> {
    let read_guard = lock::take_read(pack)?;
    let lines = bundle::read_lines(pack)?;
    let base_bytes = bundle::read_base(pack)?;
    let base_save = save::parse_bytes(&base_bytes)?;
    let is_past_base = |change: &line::Change| change.state_rev_after > base_save.state_rev;
    let stretch_to_play = stretch::find(pack, None, Some(&base_bytes))?;
    drop(read_guard);
    let pack_rev = loader::hash(pack)?;
    let stretch_to_play = stretch_to_play.filter(|stretch| stretch.save.pack_rev == pack_rev);
    let held_span = stretch::find_round_span(&lines, is_past_base);
    if from > to || !held_span.is_some_and(|(first, last)| (first..=last).contains(&from)) {
        return Ok(None);
    }
    let is_in_range = |round_index: &u64| (from..=to).contains(round_index);
    let mut round_index = base_save.round_index;
    let changes: Vec<(u64, &line::Change)> = (lines.iter())
        .filter_map(|line| match line {
            line::Line::Change(change) if is_past_base(change) => Some(change),
            line::Line::Change(_) | line::Line::Checkpoint(_) => None,
        })
        .map(|change| {
            round_index = (change.rounds.last()).map_or(round_index, |round| round.round_index);
            (round_index, change)
        })
        .filter(|(last_round_index, change)| {
            let mut round_indexes = change.rounds.iter().map(|round| round.round_index);
            round_indexes.any(|index| is_in_range(&index))
                || change.rounds.is_empty() && is_in_range(last_round_index)
        })
        .collect();
    let end_rev = changes
        .last()
        .map_or(0, |(_, change)| change.state_rev_after);
    let mut played_rounds = BTreeMap::new();
    let (mut start_rev, mut unloaded_start_rev, mut divergence) = (None, None, None);
    match stretch_to_play.map(|stretch| (loader::run(pack), stretch)) {
        Some((Ok(defs), stretch)) => {
            start_rev = Some(stretch.save.state_rev);
            let lines: Vec<line::Line> = (stretch.lines.into_iter())
                .filter(|line| line.state_rev_after() <= end_rev)
                .collect();
            let mut keep = |round: &line::Round| {
                played_rounds.insert(round.round_index, round.clone());
            };
            divergence = rounds::run_with(&lines, stretch.save, Arc::new(defs), &mut keep).err();
        }
        Some((Err(_), stretch)) => unloaded_start_rev = Some(stretch.save.state_rev),
        None => {}
    }
    let mut report = Report {
        lines: Vec::new(),
        round_span: None,
        divergence,
    };
    'changes: for (last_round_index, change) in changes {
        let is_after = |rev: Option<u64>| rev.is_some_and(|rev| change.state_rev_before >= rev);
        let is_played = is_after(start_rev);
        let note = if is_after(unloaded_start_rev) {
            "not played again: the pack does not load"
        } else {
            "not played again: the pack changed after this round"
        };
        for (round_state_rev, recorded) in (change.state_rev_before + 1..).zip(&change.rounds) {
            let shown = played_rounds.get(&recorded.round_index);
            if is_played && shown.is_none() {
                break 'changes;
            }
            let prefix = format!("r{}@{round_state_rev}", recorded.round_index);
            let first = (report.round_span).map_or(recorded.round_index, |(first, _)| first);
            report.round_span = Some((first, recorded.round_index));
            report.push_events(&prefix, "round", [&recorded.last_round_at]);
            report.push_events(&prefix, "intent", recorded.intents.iter().map(to_json));
            let Some(shown) = shown else {
                report.push_events(&prefix, "note", [note]);
                continue;
            };
            let effects = shown
                .effects
                .iter()
                .map(|effect| format!("{} {effect}", effect.rule_id.as_deref().unwrap_or("-")));
            report.push_events(&prefix, "refusal", shown.refused.iter().map(to_json));
            report.push_events(&prefix, "effect", effects);
            report.push_events(&prefix, "dice", &shown.dice);
            report.push_events(&prefix, "step", shown.extra_steps.iter().map(to_json));
        }
        let prefix = format!("r{last_round_index}@{}", change.state_rev_after);
        let rows = change.diff.rows.iter();
        report.push_events(
            &prefix,
            "row",
            rows.map(|(key, value)| format!("{key} {value}")),
        );
        for (row_key, entries) in &change.diff.entries {
            let entries = entries.iter();
            let entries = entries.map(|(key, value)| format!("{row_key} {key} {value}"));
            report.push_events(&prefix, "entry", entries);
        }
    }
    Ok(Some(report))
}

impl Report {
    /// Add a line of output for each of `texts`, after `prefix` and `event` padded to one width.
    fn push_events<T: std::fmt::Display>(
        &mut self,
        prefix: &str,
        event: &str,
        texts: impl IntoIterator<Item = T>,
    ) {
        let texts = texts.into_iter();
        (self.lines).extend(texts.map(|text| format!("{prefix} {event:<7} {text}")));
    }
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("a round's events serialize")
}
