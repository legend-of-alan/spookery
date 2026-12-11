//! Print a span of past rounds as text, one event on each line of output: what each round was
//! given, what it showed when its rules play it again, and the rows its journal line changed.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;

use super::{rounds, stretch};
use crate::loader;
use crate::store::bundle;
use crate::store::journal::divergence::{self, Divergence};
use crate::store::journal::line;
use crate::store::lock;
use crate::store::save;

/// What a trace printed: its lines of output in order, the first and last round they hold, and
/// the divergence that stopped the replay, if one did.
#[derive(Debug)]
pub struct Report {
    pub lines: Vec<String>,
    pub rounds: Option<(u64, u64)>,
    pub divergence: Option<Divergence>,
}

/// The rounds `from` through `to` of the pack at `pack`, widened to the whole journal lines that
/// hold them, a `to` past the tip ending at the tip. Each line of output starts
/// `r<round_index>@<state_rev>` and an event word: `round`, `intent`, `refusal`, `effect`, `dice`,
/// `step`, `row`, `entry` or `note`. Rounds since the last line that moved `pack_rev` are played
/// again when the pack files hash to it and load. Earlier rounds print their intents and a `note`.
/// `None` when the journal does not hold `from`, or `from` is after `to`. It reads the journal
/// under the read lock and plays the rounds after dropping it.
pub fn run(pack: &Path, from: u64, to: u64) -> Result<Option<Report>, divergence::Error> {
    let read_guard = lock::take_read(pack)?;
    let lines = bundle::read_lines(pack)?;
    let base_bytes = bundle::read_base(pack)?;
    let base_save = save::parse_bytes(&base_bytes)?;
    let is_past_base = |change: &line::Change| change.state_rev_after > base_save.state_rev;
    let changes: Vec<&line::Change> = (lines.iter())
        .filter_map(|line| match line {
            line::Line::Change(change) if is_past_base(change) => Some(change),
            _ => None,
        })
        .collect();
    let tip_pack_rev = (changes.iter().rev())
        .find_map(|change| change.get_pack_rev())
        .unwrap_or(&base_save.pack_rev);
    let stretch = if loader::hash(pack)? == tip_pack_rev {
        stretch::find(pack, None, Some(&base_bytes))?
    } else {
        None
    };
    drop(read_guard);
    let held = stretch::find_round_span(&lines, is_past_base);
    if from > to || !held.is_some_and(|(first, last)| (first..=last).contains(&from)) {
        return Ok(None);
    }
    let mut round_index = base_save.round_index;
    let changes: Vec<(u64, &line::Change)> = (changes.into_iter())
        .map(|change| {
            round_index = change
                .rounds
                .last()
                .map_or(round_index, |round| round.round_index);
            (round_index, change)
        })
        .filter(|(last_round_index, change)| {
            let mut round_indexes = change.rounds.iter().map(|round| round.round_index);
            if change.rounds.is_empty() {
                (from..=to).contains(last_round_index)
            } else {
                round_indexes.any(|round_index| (from..=to).contains(&round_index))
            }
        })
        .collect();
    let (replayed, played_from_rev, divergence) = play(pack, stretch, &changes);
    let mut report = Report {
        lines: Vec::new(),
        rounds: None,
        divergence,
    };
    'lines: for (last_round_index, change) in changes {
        let is_played = played_from_rev.is_some_and(|rev| change.state_rev_before >= rev);
        for (position, recorded) in (1..).zip(&change.rounds) {
            let shown = replayed.get(&recorded.round_index);
            if is_played && shown.is_none() {
                break 'lines;
            }
            let prefix = format!(
                "r{}@{}",
                recorded.round_index,
                change.state_rev_before + position
            );
            report.push(&prefix, "round", [&recorded.last_round_at]);
            report.push(&prefix, "intent", recorded.intents.iter().map(to_json));
            let Some(shown) = shown else {
                let note = "not played again: the pack changed after this round";
                report.push(&prefix, "note", [note]);
                continue;
            };
            report.push(&prefix, "refusal", shown.refused.iter().map(to_json));
            report.push(
                &prefix,
                "effect",
                (shown.effects.iter())
                    .map(|effect| format!("{} {effect}", effect.rule_id.as_deref().unwrap_or("-"))),
            );
            report.push(&prefix, "dice", &shown.dice);
            report.push(&prefix, "step", shown.extra_steps.iter().map(to_json));
            let first = report
                .rounds
                .map_or(recorded.round_index, |(first, _)| first);
            report.rounds = Some((first, recorded.round_index));
        }
        let prefix = format!("r{last_round_index}@{}", change.state_rev_after);
        let rows = change.diff.rows.iter();
        report.push(
            &prefix,
            "row",
            rows.map(|(key, value)| format!("{key} {value}")),
        );
        for (row_key, entries) in &change.diff.entries {
            let entries = entries.iter();
            let entries = entries.map(|(key, value)| format!("{row_key} {key} {value}"));
            report.push(&prefix, "entry", entries);
        }
    }
    Ok(Some(report))
}

impl Report {
    /// Add a line of output for each of `texts`, after `prefix` and `event` padded to one width.
    fn push<T: std::fmt::Display>(
        &mut self,
        prefix: &str,
        event: &str,
        texts: impl IntoIterator<Item = T>,
    ) {
        let lines = texts.into_iter();
        (self.lines).extend(lines.map(|text| format!("{prefix} {event:<7} {text}")));
    }
}

/// Play the lines of `stretch` up to the last of `changes` again, when the pack loads. It gives
/// each round of `changes` it played by its index, the `state_rev` the stretch starts from, and
/// what did not play the same way again, if anything.
fn play(
    pack: &Path,
    stretch: Option<stretch::Stretch>,
    changes: &[(u64, &line::Change)],
) -> (BTreeMap<u64, line::Round>, Option<u64>, Option<Divergence>) {
    let mut replayed = BTreeMap::new();
    let (Some(stretch), Ok(defs)) = (stretch, loader::run(pack)) else {
        return (replayed, None, None);
    };
    let end_rev = changes
        .last()
        .map_or(0, |(_, change)| change.state_rev_after);
    let first_round_index = (changes.iter())
        .find_map(|(_, change)| change.rounds.first())
        .map_or(u64::MAX, |round| round.round_index);
    let lines: Vec<line::Line> = (stretch.lines.into_iter())
        .filter(|line| line.state_rev_after() <= end_rev)
        .collect();
    let start_rev = stretch.save.state_rev;
    let mut keep = |round: &line::Round| {
        if round.round_index >= first_round_index {
            replayed.insert(round.round_index, round.clone());
        }
    };
    let played = rounds::run_with(&lines, stretch.save, Arc::new(defs), &mut keep);
    (replayed, Some(start_rev), played.err())
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("a round's events serialize")
}
