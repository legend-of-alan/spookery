//! Compare two out folders of the same cases: pair each trial both hold, have the judge decide
//! each pair and each case's two sets of trials, and tally its verdicts into a report.

pub mod report;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use spookery_model::http_model::HttpModel;
use tracing::Instrument;

use crate::judge::{self, Subject};
use crate::trial::{self, Outcome};

/// Compares the out folder `a_dir` with `b_dir` through the judge on `http_model`, one call
/// after another, and writes the report to `out_path` as JSON. A trial only one side holds is
/// skipped, and `report_warning` gets a line for it and for each judge call asked again for an
/// invalid `record_verdict`. An error is an out folder it cannot read, a judge call that
/// failed, or a report file it cannot write, and stops the comparison.
pub async fn run(
    a_dir: &Path,
    b_dir: &Path,
    out_path: &Path,
    http_model: HttpModel,
    mut report_warning: impl FnMut(&str),
) -> Result<report::Report, String> {
    let (a_cases, b_cases) = (crate::read_out_dir(a_dir)?, crate::read_out_dir(b_dir)?);
    let case_ids: BTreeSet<&String> = a_cases.keys().chain(b_cases.keys()).collect();
    let mut cases = Vec::new();
    for case_id in case_ids {
        let trials = [&a_cases, &b_cases].map(|side| side.get(case_id));
        let case = judge_case(&http_model, case_id, trials, &mut report_warning).await?;
        cases.push(case);
    }
    let report = report::Report::new(cases);
    let text = serde_json::to_string_pretty(&report).expect("a report is JSON");
    fs::write(out_path, text + "\n").map_err(|err| format!("{}: {err}", out_path.display()))?;
    Ok(report)
}

/// Judges each trial both sides hold whose two outcomes are `done`, then the case's two sets
/// of those trials when there are 2 or more. A trial only one side holds is warned about and
/// skipped.
async fn judge_case(
    http_model: &HttpModel,
    case_id: &str,
    [a_trials, b_trials]: [Option<&BTreeMap<u32, trial::Trial>>; 2],
    report_warning: &mut impl FnMut(&str),
) -> Result<report::CaseVerdicts, String> {
    let empty_trials = BTreeMap::new();
    let (a_trials, b_trials) = (
        a_trials.unwrap_or(&empty_trials),
        b_trials.unwrap_or(&empty_trials),
    );
    let trial_indexes: BTreeSet<&u32> = a_trials.keys().chain(b_trials.keys()).collect();
    let (mut pairs, mut unjudged_pairs) = (Vec::new(), Vec::new());
    let (mut a_set, mut b_set) = (Vec::new(), Vec::new());
    for &trial_index in trial_indexes {
        let (a_trial, b_trial) = match (a_trials.get(&trial_index), b_trials.get(&trial_index)) {
            (Some(a_trial), Some(b_trial)) => (a_trial, b_trial),
            (a_trial, _) => {
                let side = if a_trial.is_some() { "A" } else { "B" };
                report_warning(&format!(
                    "skipped {case_id}/{trial_index}: only side {side} has it"
                ));
                continue;
            }
        };
        if !matches!(a_trial.outcome, Outcome::Done) || !matches!(b_trial.outcome, Outcome::Done) {
            unjudged_pairs.push(report::UnjudgedPair::new(trial_index, [a_trial, b_trial]));
            continue;
        }
        let (a_text, b_text) = (render_transcript(a_trial), render_transcript(b_trial));
        let span = tracing::info_span!(
            "eval_judge",
            spookery.case_id = case_id,
            spookery.trial_index = trial_index,
        );
        let subject = Subject::Pair([&a_text, &b_text]);
        let label = format!("{case_id}/{trial_index}");
        let decision = (judge::decide(http_model, &subject, &label, report_warning))
            .instrument(span)
            .await?;
        pairs.push(report::JudgedPair::new(trial_index, decision));
        a_set.push(a_text);
        b_set.push(b_text);
    }
    let mut variety = None;
    if a_set.len() >= 2 {
        let span = tracing::info_span!("eval_judge", spookery.case_id = case_id);
        let a_texts: Vec<&str> = a_set.iter().map(String::as_str).collect();
        let b_texts: Vec<&str> = b_set.iter().map(String::as_str).collect();
        let subject = Subject::Set([&a_texts, &b_texts]);
        let label = format!("{case_id} variety");
        let decision = (judge::decide(http_model, &subject, &label, report_warning))
            .instrument(span)
            .await?;
        variety = Some(decision);
    }
    Ok(report::CaseVerdicts::new(
        case_id,
        pairs,
        variety,
        unjudged_pairs,
    ))
}

/// A trial's transcript as the judge reads it: every line except the `hello`, as written.
fn render_transcript(trial: &trial::Trial) -> String {
    let is_hello = |line: &str| {
        serde_json::from_str::<serde_json::Value>(line)
            .is_ok_and(|message| message["get"]["payload"]["kind"] == "hello")
    };
    (trial.transcript.iter())
        .filter(|line| !is_hello(line))
        .map(|line| format!("{line}\n"))
        .collect()
}
