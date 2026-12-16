//! Compare two out folders of the same cases: pair each trial both hold, have the judge decide
//! each pair and each case's two sets of trials, and tally its verdicts into a report.

mod report;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use spookery_model::http_model::HttpModel;
use tracing::Instrument;

use crate::judge::{self, Heading};
use crate::trial::{self, Outcome};

pub use report::Report;

/// Compares the out folder `a_dir` with `b_dir` through the judge on `http_model`, one call
/// after another, and writes the report to `out_path` as JSON. A trial only one side holds is
/// skipped, and `report_warning` gets a line for it and for each judge call asked again for an
/// invalid `record_verdict`. An error is an out folder it cannot read, or a judge call that
/// failed, and stops the comparison.
pub async fn run(
    a_dir: &Path,
    b_dir: &Path,
    out_path: &Path,
    http_model: HttpModel,
    mut report_warning: impl FnMut(&str),
) -> Result<Report, String> {
    let (a_cases, b_cases) = (crate::read_out_dir(a_dir)?, crate::read_out_dir(b_dir)?);
    let mut case_ids: Vec<&String> = a_cases.keys().chain(b_cases.keys()).collect();
    case_ids.sort();
    case_ids.dedup();
    let no_trials = BTreeMap::new();
    let mut report = Report::default();
    for case_id in case_ids {
        let a_trials = a_cases.get(case_id).unwrap_or(&no_trials);
        let b_trials = b_cases.get(case_id).unwrap_or(&no_trials);
        for (trial_index, side) in (a_trials.keys().map(|index| (index, "A")))
            .chain(b_trials.keys().map(|index| (index, "B")))
        {
            if !a_trials.contains_key(trial_index) || !b_trials.contains_key(trial_index) {
                report_warning(&format!(
                    "skipped {case_id}/{trial_index}: only side {side} has it"
                ));
            }
        }
        let trials = [a_trials, b_trials];
        let case_verdicts = judge_case(
            &http_model,
            case_id,
            trials,
            &mut report,
            &mut report_warning,
        )
        .await?;
        report.cases.push(case_verdicts);
    }
    report.count_totals();
    let text = serde_json::to_string_pretty(&report).expect("a report is JSON");
    fs::write(out_path, text + "\n").map_err(|err| format!("{}: {err}", out_path.display()))?;
    Ok(report)
}

/// Judges each trial both sides hold whose two outcomes are `done`, then the case's two sets
/// of those trials when there are 2 or more, and counts each paired trial that did not end
/// `done` in `report`.
async fn judge_case(
    http_model: &HttpModel,
    case_id: &str,
    [a_trials, b_trials]: [&BTreeMap<u32, trial::Trial>; 2],
    report: &mut Report,
    report_warning: &mut impl FnMut(&str),
) -> Result<report::CaseVerdicts, String> {
    let mut case_verdicts = report::CaseVerdicts::new(case_id);
    let (mut a_set, mut b_set) = (Vec::new(), Vec::new());
    for (&trial_index, a_trial) in a_trials {
        let Some(b_trial) = b_trials.get(&trial_index) else {
            continue;
        };
        let is_done = |trial: &trial::Trial| matches!(trial.outcome, Outcome::Done);
        report.not_done_counts.a += u32::from(!is_done(a_trial));
        report.not_done_counts.b += u32::from(!is_done(b_trial));
        if !is_done(a_trial) || !is_done(b_trial) {
            case_verdicts.add_unjudged(trial_index, &a_trial.outcome, &b_trial.outcome);
            continue;
        }
        let (a_text, b_text) = (render_transcript(a_trial), render_transcript(b_trial));
        let span = tracing::info_span!(
            "eval_judge",
            spookery.case_id = case_id,
            spookery.trial_index = trial_index,
        );
        let decision = judge::decide(
            http_model,
            judge::TRIAL_DIMENSIONS,
            Heading::Transcript,
            [&[a_text.as_str()], &[b_text.as_str()]],
            &format!("{case_id}/{trial_index}"),
            report_warning,
        )
        .instrument(span)
        .await?;
        case_verdicts.add_pair(trial_index, decision);
        a_set.push(a_text);
        b_set.push(b_text);
    }
    if a_set.len() >= 2 {
        let span = tracing::info_span!("eval_judge", spookery.case_id = case_id);
        let a_texts: Vec<&str> = a_set.iter().map(String::as_str).collect();
        let b_texts: Vec<&str> = b_set.iter().map(String::as_str).collect();
        let decision = judge::decide(
            http_model,
            judge::SET_DIMENSIONS,
            Heading::Set,
            [&a_texts, &b_texts],
            &format!("{case_id} variety"),
            report_warning,
        )
        .instrument(span)
        .await?;
        case_verdicts.variety = Some(decision);
    }
    case_verdicts.count();
    Ok(case_verdicts)
}

/// A trial's transcript lines as the judge reads them: each line as written but `hello`.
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
