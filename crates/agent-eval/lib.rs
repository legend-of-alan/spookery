//! The agent eval harness: play frozen cases through the model GM and keep what it saw and said.
//!
//! A case folder holds two files. `case.json` is `{"pack": "<pack folder>", "gm_turns": <N>,
//! "recall": [...], "forbid": [...]}`, where the pack folder is a path from the case folder to a
//! pack with its own `state/save.yaml`, `gm_turns`, at least 1, is how many GM turns end a
//! trial, `recall`, at least one string, lists the facts the GM's speech must hold, and the
//! optional `forbid` lists the facts it must not hold. Unknown keys are an error.
//! `seats.jsonl` holds the players' lines in the `crates/protocol/sessions/v14.jsonl` shape:
//! `send` lines only, each with an `id` and a `connection` of `player:<actor>`. Each line is
//! sent after the reply to the one before.
//!
//! Each trial plays on a fresh copy of the pack in a temp folder, so the case and its pack are
//! never written and every trial starts from the same bytes. The out folder holds one folder per
//! trial, `<case_id>/<trial_index>/`, counted from 1, where `case_id` is the case folder's name.
//! It holds `transcript.jsonl`, each message the GM's connection sent and read in the
//! `v14.jsonl` shape, and `result.json`: an `outcome` of `done`, `timed_out` or `agent_failed`,
//! an `error` beside `agent_failed`, and the `failures` the checks found in the transcript,
//! as in `{"outcome": "done", "failures": [{"check": "recall", "detail": "..."}]}`.

mod case;
pub mod check;
pub mod trial;

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use spookery_model::http_model::HttpModel;
use tracing::Instrument;

/// Plays each case in `case_dirs` `trial_count` times through `http_model`, each trial within
/// `timeout`, and writes each trial's folder under `out_dir`. Every case is read before any
/// plays, and two cases with the same folder name are an error. `report` gets each trial's
/// case id, index, outcome and check failures once its folder is written.
/// An error is a problem with a case or the harness, and stops the agent eval. A failed check
/// is not one.
pub async fn run(
    case_dirs: &[PathBuf],
    out_dir: &Path,
    trial_count: NonZeroU32,
    timeout: Duration,
    http_model: HttpModel,
    mut report: impl FnMut(&str, u32, &trial::Outcome, &[check::Failure]),
) -> Result<(), String> {
    let cases = (case_dirs.iter())
        .map(|case_dir| case::Case::read(case_dir))
        .collect::<Result<Vec<_>, _>>()?;
    for (index, case) in cases.iter().enumerate() {
        if cases[..index].iter().any(|earlier| earlier.id == case.id) {
            return Err(format!("two cases have the id {}", case.id));
        }
    }
    let http_model = Arc::new(http_model);
    for case in &cases {
        let span = tracing::info_span!("eval_case", spookery.case_id = case.id.as_str());
        async {
            for trial_index in 1..=trial_count.get() {
                let trial = trial::play(case, trial_index, &http_model, timeout).await?;
                let failures = check::run(case, &trial.transcript);
                let trial_dir = out_dir.join(&case.id).join(trial_index.to_string());
                write_trial(&trial_dir, &trial, &failures)?;
                report(&case.id, trial_index, &trial.outcome, &failures);
            }
            Ok::<(), String>(())
        }
        .instrument(span)
        .await?;
    }
    Ok(())
}

/// Writes `transcript.jsonl` and `result.json`, with its `failures`, into `trial_dir`,
/// creating it.
fn write_trial(
    trial_dir: &Path,
    trial: &trial::Trial,
    failures: &[check::Failure],
) -> Result<(), String> {
    let write = |file_name: &str, text: String| {
        let file_path = trial_dir.join(file_name);
        fs::write(&file_path, text).map_err(|err| format!("{}: {err}", file_path.display()))
    };
    fs::create_dir_all(trial_dir).map_err(|err| format!("{}: {err}", trial_dir.display()))?;
    let transcript = (trial.transcript.iter()).map(|line| format!("{}\n", line.to_json()));
    write("transcript.jsonl", transcript.collect())?;
    let mut result = serde_json::json!({"outcome": trial.outcome.as_str()});
    if let trial::Outcome::AgentFailed { error } = &trial.outcome {
        result["error"] = serde_json::Value::from(error.as_str());
    }
    let failures_json = failures.iter().map(
        |failure| serde_json::json!({"check": failure.check.as_str(), "detail": failure.detail}),
    );
    result["failures"] = serde_json::Value::from_iter(failures_json);
    write("result.json", format!("{result}\n"))
}
