//! Compare two runs of the same cases: pair each trial both runs hold, have the judge decide
//! each pair and each case's two sets of trials, and tally its verdicts into a report.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;
use spookery_model::http_model::HttpModel;
use tracing::Instrument;

use crate::judge::{self, Verdict};

/// What `run` decided, as `comparison.json` holds it. Display is the terminal table.
#[derive(Serialize)]
pub struct Report {
    /// Each case either run holds, by id.
    cases: Vec<CaseReport>,
    /// Each dimension's counts over every case.
    total: Vec<Tally>,
    /// How many paired trials of each side did not end `done`.
    not_done: SideCounts,
}

/// One case's verdicts and counts.
#[derive(Serialize)]
struct CaseReport {
    case_id: String,
    tally: Vec<Tally>,
    pairs: Vec<JudgedPair>,
    /// The verdict on the two sets of trials, when both runs have 2 or more `done` pairs.
    variety: Option<judge::Decision>,
    not_judged: Vec<UnjudgedPair>,
}

/// One dimension's counts: the pairs or sets judged, and how many each verdict got.
#[derive(Default, Serialize)]
struct Tally {
    dimension: &'static str,
    pairs: u32,
    a: u32,
    b: u32,
    tie: u32,
    unsure: u32,
}

#[derive(Serialize)]
struct JudgedPair {
    trial_index: u32,
    #[serde(flatten)]
    decision: judge::Decision,
}

/// A pair where either trial did not end `done`, with both outcomes.
#[derive(Serialize)]
struct UnjudgedPair {
    trial_index: u32,
    a: String,
    b: String,
}

#[derive(Default, Serialize)]
struct SideCounts {
    a: u32,
    b: u32,
}

/// Compares the run folder `a_dir` with `b_dir` through the judge on `http_model`, one call
/// after another, and writes the report to `out_path` as JSON. A trial only one run holds is
/// skipped, and `report_warning` gets a line for it and for each retried judge call. An error
/// is a problem with a run folder or a judge error, and stops the comparison.
pub async fn run(
    a_dir: &Path,
    b_dir: &Path,
    out_path: &Path,
    http_model: HttpModel,
    mut report_warning: impl FnMut(&str),
) -> Result<Report, String> {
    let (a_run, b_run) = (read_run(a_dir)?, read_run(b_dir)?);
    let mut case_ids: Vec<&String> = a_run.keys().chain(b_run.keys()).collect();
    case_ids.sort();
    case_ids.dedup();
    let no_trials = BTreeMap::new();
    let mut report = Report {
        cases: Vec::new(),
        total: Vec::new(),
        not_done: SideCounts::default(),
    };
    for case_id in case_ids {
        let a_trials = a_run.get(case_id).unwrap_or(&no_trials);
        let b_trials = b_run.get(case_id).unwrap_or(&no_trials);
        for (trial_index, side) in (a_trials.keys().map(|index| (index, "A")))
            .chain(b_trials.keys().map(|index| (index, "B")))
        {
            if !a_trials.contains_key(trial_index) || !b_trials.contains_key(trial_index) {
                report_warning(&format!(
                    "skipped {case_id}/{trial_index}: only run {side} has it"
                ));
            }
        }
        let case_report = judge_case(
            &http_model,
            case_id,
            a_trials,
            b_trials,
            &mut report.not_done,
            &mut report_warning,
        )
        .await?;
        report.cases.push(case_report);
    }
    report.total = count_verdicts(report.cases.iter().flat_map(CaseReport::decisions));
    let text = serde_json::to_string_pretty(&report).expect("a report is JSON");
    fs::write(out_path, text + "\n").map_err(|err| format!("{}: {err}", out_path.display()))?;
    Ok(report)
}

/// One trial as a run folder holds it.
struct Trial {
    outcome: String,
    /// `transcript.jsonl` without its `hello` line.
    transcript: String,
}

/// Every trial under `run_dir`, by case id and trial index.
fn read_run(run_dir: &Path) -> Result<BTreeMap<String, BTreeMap<u32, Trial>>, String> {
    let path_error = |dir: &Path, err: std::io::Error| format!("{}: {err}", dir.display());
    let mut cases = BTreeMap::new();
    for case_entry in fs::read_dir(run_dir).map_err(|err| path_error(run_dir, err))? {
        let case_dir = case_entry.map_err(|err| path_error(run_dir, err))?.path();
        if !case_dir.is_dir() {
            continue;
        }
        let mut trials = BTreeMap::new();
        for trial_entry in fs::read_dir(&case_dir).map_err(|err| path_error(&case_dir, err))? {
            let trial_dir = trial_entry
                .map_err(|err| path_error(&case_dir, err))?
                .path();
            let trial_index = (trial_dir.file_name().and_then(|name| name.to_str()))
                .and_then(|name| name.parse::<u32>().ok())
                .ok_or_else(|| format!("{} is not a trial folder", trial_dir.display()))?;
            trials.insert(trial_index, read_trial(&trial_dir)?);
        }
        let case_id = case_dir.file_name().unwrap_or_default().to_string_lossy();
        cases.insert(case_id.into_owned(), trials);
    }
    Ok(cases)
}

/// The outcome in `result.json` and the lines of `transcript.jsonl` but `hello`.
fn read_trial(trial_dir: &Path) -> Result<Trial, String> {
    let read = |file_name: &str| {
        let file_path = trial_dir.join(file_name);
        fs::read_to_string(&file_path).map_err(|err| format!("{}: {err}", file_path.display()))
    };
    let result: Value = serde_json::from_str(&read("result.json")?)
        .map_err(|err| format!("{}: {err}", trial_dir.join("result.json").display()))?;
    let outcome = (result.get("outcome").and_then(Value::as_str))
        .ok_or_else(|| format!("{} has no outcome", trial_dir.join("result.json").display()))?;
    let is_hello = |line: &str| {
        serde_json::from_str::<Value>(line)
            .is_ok_and(|message| message["get"]["payload"]["kind"] == "hello")
    };
    let transcript = read("transcript.jsonl")?;
    let lines = transcript.lines().filter(|line| !is_hello(line));
    Ok(Trial {
        outcome: outcome.to_string(),
        transcript: lines.map(|line| format!("{line}\n")).collect(),
    })
}

/// Judges each trial both runs hold whose two outcomes are `done`, then the case's two sets
/// of those trials when there are 2 or more, and counts each other pair's side that did not
/// end `done` into `not_done`.
async fn judge_case(
    http_model: &HttpModel,
    case_id: &str,
    a_trials: &BTreeMap<u32, Trial>,
    b_trials: &BTreeMap<u32, Trial>,
    not_done: &mut SideCounts,
    report_warning: &mut impl FnMut(&str),
) -> Result<CaseReport, String> {
    let mut case_report = CaseReport {
        case_id: case_id.to_string(),
        tally: Vec::new(),
        pairs: Vec::new(),
        variety: None,
        not_judged: Vec::new(),
    };
    let (mut a_set, mut b_set) = (Vec::new(), Vec::new());
    for (&trial_index, a_trial) in a_trials {
        let Some(b_trial) = b_trials.get(&trial_index) else {
            continue;
        };
        not_done.a += u32::from(a_trial.outcome != "done");
        not_done.b += u32::from(b_trial.outcome != "done");
        if a_trial.outcome != "done" || b_trial.outcome != "done" {
            case_report.not_judged.push(UnjudgedPair {
                trial_index,
                a: a_trial.outcome.clone(),
                b: b_trial.outcome.clone(),
            });
            continue;
        }
        let (a_side, b_side) = ([a_trial.transcript.clone()], [b_trial.transcript.clone()]);
        let span = tracing::info_span!(
            "eval_judge",
            spookery.case_id = case_id,
            spookery.trial_index = trial_index,
        );
        let subject = format!("{case_id}/{trial_index}");
        let decision = judge::decide(
            http_model,
            judge::TRIAL_DIMENSIONS,
            &a_side,
            &b_side,
            &subject,
            report_warning,
        )
        .instrument(span)
        .await?;
        case_report.pairs.push(JudgedPair {
            trial_index,
            decision,
        });
        let [a_transcript] = a_side;
        let [b_transcript] = b_side;
        a_set.push(a_transcript);
        b_set.push(b_transcript);
    }
    if a_set.len() >= 2 {
        let span = tracing::info_span!("eval_judge", spookery.case_id = case_id);
        let subject = format!("{case_id} variety");
        let decision = judge::decide(
            http_model,
            judge::SET_DIMENSIONS,
            &a_set,
            &b_set,
            &subject,
            report_warning,
        )
        .instrument(span)
        .await?;
        case_report.variety = Some(decision);
    }
    case_report.tally = count_verdicts(case_report.decisions());
    Ok(case_report)
}

impl CaseReport {
    /// Each pair's decision, then the variety decision.
    fn decisions(&self) -> impl Iterator<Item = &judge::Decision> {
        (self.pairs.iter().map(|pair| &pair.decision)).chain(&self.variety)
    }
}

/// Each dimension's counts over `decisions`, in the judge's dimension order.
fn count_verdicts<'r>(decisions: impl Iterator<Item = &'r judge::Decision>) -> Vec<Tally> {
    let mut tallies: Vec<Tally> = (judge::TRIAL_DIMENSIONS.iter())
        .chain(judge::SET_DIMENSIONS)
        .map(|&dimension| Tally {
            dimension,
            ..Tally::default()
        })
        .collect();
    for (dimension, verdict) in decisions.flat_map(|decision| &decision.verdicts) {
        let tally = (tallies.iter_mut())
            .find(|tally| tally.dimension == *dimension)
            .expect("the judge only asks for its own dimensions");
        tally.pairs += 1;
        *match verdict {
            Verdict::A => &mut tally.a,
            Verdict::B => &mut tally.b,
            Verdict::Tie => &mut tally.tie,
            Verdict::Unsure => &mut tally.unsure,
        } += 1;
    }
    tallies.retain(|tally| tally.pairs > 0);
    tallies
}

impl fmt::Display for Report {
    /// One row per case and dimension and one total row per dimension, then each unsure
    /// verdict, each pair not judged, and each side's count of trials not `done`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let case_width = (self.cases.iter())
            .map(|case| case.case_id.len())
            .chain(["total".len()])
            .max()
            .unwrap_or_default()
            + 3;
        writeln!(
            formatter,
            "{:<case_width$}{:<21}{:>5}{:>3}{:>3}{:>5}{:>8}",
            "case", "dimension", "pairs", "A", "B", "tie", "unsure"
        )?;
        let mut write_row = |case_id: &str, tally: &Tally| {
            writeln!(
                formatter,
                "{case_id:<case_width$}{:<21}{:>5}{:>3}{:>3}{:>5}{:>8}",
                tally.dimension, tally.pairs, tally.a, tally.b, tally.tie, tally.unsure
            )
        };
        for case in &self.cases {
            for tally in &case.tally {
                write_row(&case.case_id, tally)?;
            }
        }
        for tally in &self.total {
            write_row("total", tally)?;
        }
        for case in &self.cases {
            let pairs = (case.pairs.iter()).map(|pair| {
                (
                    format!("{}/{}", case.case_id, pair.trial_index),
                    &pair.decision,
                )
            });
            let variety = (case.variety.iter()).map(|decision| (case.case_id.clone(), decision));
            for (subject, decision) in pairs.chain(variety) {
                for (dimension, verdict) in &decision.verdicts {
                    if *verdict == Verdict::Unsure {
                        writeln!(formatter, "unsure: {subject} {dimension}")?;
                    }
                }
            }
            for pair in &case.not_judged {
                writeln!(
                    formatter,
                    "not judged: {}/{} A {}, B {}",
                    case.case_id, pair.trial_index, pair.a, pair.b
                )?;
            }
        }
        writeln!(
            formatter,
            "not done: A {}, B {}",
            self.not_done.a, self.not_done.b
        )
    }
}
