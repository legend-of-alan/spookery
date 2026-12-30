//! Print a range of past rounds as text, one event on each line of output: what each round was
//! given, what it showed when its rules play it again, and the rows its journal line changed.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;

use super::{rounds, stretch};
use crate::loader::{self, pack_files};
use crate::storage::bundle;
use crate::storage::journal::divergence::{self, Divergence};
use crate::storage::journal::line;
use crate::storage::lock;
use crate::storage::pack_versions;
use crate::storage::save;

/// What a trace gives to print: its lines of output in order, the first and last round they hold,
/// and the divergence that stopped the replay, if one did.
#[derive(Debug)]
pub struct Report {
    pub lines: Vec<String>,
    pub round_range: Option<(u64, u64)>,
    pub divergence: Option<Divergence>,
}

/// The rounds `from` through `to` of the pack at `pack`, widened to the whole journal lines that
/// hold them, a `to` past the tip ending at the tip. Each line of output starts
/// `r<round_index>@<state_rev>` and an event word: `round`, `intent`, `refusal`, `effect`, `dice`,
/// `step`, `row`, `entry` or `note`. Each round is played again under the pack version it ran
/// under: the pack files when they hash to it, else its stored version. Rounds whose version is not
/// stored or does not load print their intents and a `note` that they were not played again.
/// `None` when `from` is after `to`, when `from` is outside the rounds the journal spans, or when
/// every round of the range was an empty tick. It reads the journal and the stored versions under
/// the read lock and plays the rounds after dropping it.
pub fn run(pack: &Path, from: u64, to: u64) -> Result<Option<Report>, divergence::Error> {
    let read_guard = lock::take_read(pack)?;
    let lines = bundle::read_lines(pack)?;
    let base_bytes = bundle::read_base(pack)?;
    let base_save = save::parse_bytes(&base_bytes)?;
    let is_past_base = |change: &line::Change| change.state_rev_after > base_save.state_rev;
    let held_range = stretch::find_round_range(&lines, is_past_base);
    if from > to || !held_range.is_some_and(|(first, last)| (first..=last).contains(&from)) {
        return Ok(None);
    }
    let is_in_range = |round_index: &u64| (from..=to).contains(round_index);
    let mut round_index = base_save.round_index;
    let mut changes: Vec<(u64, &line::Change)> = (lines.iter())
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
    if changes.is_empty() {
        return Ok(None);
    }
    let current_files = pack_files::read_yaml_files(pack)?;
    let current_pack_rev = loader::hash_files(&current_files);
    let mut stretches = Vec::new();
    for end_rev in list_stretch_end_revs(&changes, base_save.state_rev) {
        let newest_first = (lines.iter().rev())
            .filter(|line| line.state_rev_after() <= end_rev)
            .map(|line| Ok(line.clone()));
        if let Some(stretch) = stretch::find(pack, newest_first, None, Some(&base_bytes))? {
            let (files, unplayed_note) = if stretch.save.pack_rev == current_pack_rev {
                let files = Some(current_files.clone());
                (files, "not played again: the pack does not load")
            } else {
                let files = pack_versions::read(pack, &stretch.save.pack_rev);
                (files, "not played again: the pack changed after this round")
            };
            stretches.push(VersionedStretch {
                stretch,
                files,
                unplayed_note,
            });
        }
    }
    drop(read_guard);
    let (round_results, divergence) = run_stretches(stretches);
    if let Some(divergence) = &divergence {
        changes.retain(|(_, change)| change.state_rev_after <= divergence.state_rev);
    }
    let mut report = Report {
        lines: Vec::new(),
        round_range: None,
        divergence,
    };
    'changes: for (last_round_index, change) in changes {
        for (round_state_rev, recorded) in (change.state_rev_before + 1..).zip(&change.rounds) {
            let Some(round_result) = round_results.get(&recorded.round_index) else {
                break 'changes;
            };
            let prefix = format!("r{}@{round_state_rev}", recorded.round_index);
            let first = (report.round_range).map_or(recorded.round_index, |(first, _)| first);
            report.round_range = Some((first, recorded.round_index));
            report.push_events(&prefix, "round", [&recorded.last_round_at]);
            report.push_events(&prefix, "intent", recorded.intents.iter().map(to_json));
            let shown = match round_result {
                Ok(shown) => shown,
                Err(note) => {
                    report.push_events(&prefix, "note", [note]);
                    continue;
                }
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

/// The `state_rev` each stretch of `changes` under one `pack_rev` ends at, oldest first, leaving
/// out one that ends at or before `base_rev`.
fn list_stretch_end_revs(changes: &[(u64, &line::Change)], base_rev: u64) -> Vec<u64> {
    let revs_before_pack_change = (changes.iter())
        .filter(|(_, change)| change.get_pack_rev().is_some())
        .map(|(_, change)| change.state_rev_before);
    let last_rev = changes.last().map(|(_, change)| change.state_rev_after);
    let end_revs = revs_before_pack_change.chain(last_rev);
    end_revs.filter(|end_rev| *end_rev > base_rev).collect()
}

/// A stretch to play again. `files` are the pack version it ran under, when they are stored, and
/// its rounds print `unplayed_note` when those are missing or do not load.
struct VersionedStretch {
    stretch: stretch::Stretch,
    files: Option<Vec<(String, Vec<u8>)>>,
    unplayed_note: &'static str,
}

/// Each round by its index, as it played again or as the note its stretch carries.
type RoundResults = BTreeMap<u64, Result<line::Round, &'static str>>;

/// Each round of `stretches`, played again under its stretch's files. A divergence ends it, and the
/// rounds after are left out.
fn run_stretches(stretches: Vec<VersionedStretch>) -> (RoundResults, Option<Divergence>) {
    let mut round_results = RoundResults::new();
    for VersionedStretch {
        stretch,
        files,
        unplayed_note,
    } in stretches
    {
        let Some(defs) = files.and_then(|files| loader::run_files(&files).ok()) else {
            for line in &stretch.lines {
                if let line::Line::Change(change) = line {
                    let round_indexes = change.rounds.iter().map(|round| round.round_index);
                    round_results.extend(round_indexes.map(|index| (index, Err(unplayed_note))));
                }
            }
            continue;
        };
        let mut keep_round = |round: &line::Round| {
            round_results.insert(round.round_index, Ok(round.clone()));
        };
        let result = rounds::run_with(
            &stretch.lines,
            stretch.save,
            Arc::new(defs),
            &mut keep_round,
        );
        if let Err(divergence) = result {
            return (round_results, Some(divergence));
        }
    }
    (round_results, None)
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
