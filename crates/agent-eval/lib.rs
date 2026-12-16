//! The agent eval harness: run frozen cases through the model GM and keep what it saw and said.
//!
//! A case folder holds two files. `case.json` is `{"pack": "<pack folder>", "gm_turns": <N>}`,
//! where the pack folder is a path from the case folder to a pack with its own
//! `state/save.yaml`, and `gm_turns`, at least 1, is how many GM turns end a trial. Unknown keys
//! are an error. `seats.jsonl` holds the players' lines in the
//! `crates/protocol/sessions/v15.jsonl` shape: `send` lines only, each with an `id` and a
//! `connection` of `player:<actor>`. Each line is sent after the reply to the one before.
//!
//! Each trial runs on a fresh copy of the pack in a temp folder, so the case and its pack are
//! never written and every trial starts from the same bytes. The out folder holds one folder per
//! trial, `<case_id>/<trial_index>/`, counted from 1, where `case_id` is the case folder's name.
//! It holds `transcript.jsonl`, each message the GM's connection sent and read in the
//! `v15.jsonl` shape, and `result.json`: `{"outcome": "done"}`, `{"outcome": "timed_out"}` or
//! `{"outcome": "agent_failed", "error": "..."}`.
//!
//! `compare::run` reads two such out folders and has a judge model pick the better GM on each
//! trial both hold, and on each case's set of trials, in both orders. `judge` owns the
//! dimensions, the `record_verdict` tool and the rubric, and `compare` owns the pairing and the
//! report.

mod case;
pub mod compare;
mod judge;
pub mod trial;

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use spookery_model::http_model::HttpModel;
use tracing::Instrument;

/// Runs each case in `case_dirs` `trial_count` times through `http_model`, each trial within
/// `timeout`, and writes each trial's folder under `out_dir`. Every case is read before any
/// runs, and two cases with the same folder name are an error. `report` gets each trial's
/// case id, index and outcome once its folder is written.
/// An error is a problem with a case or the harness, and stops the agent eval.
pub async fn run(
    case_dirs: &[PathBuf],
    out_dir: &Path,
    trial_count: NonZeroU32,
    timeout: Duration,
    http_model: HttpModel,
    mut report: impl FnMut(&str, u32, &trial::Outcome),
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
                let trial = trial::run(case, trial_index, &http_model, timeout).await?;
                let trial_dir = out_dir.join(&case.id).join(trial_index.to_string());
                write_trial(&trial_dir, &trial)?;
                report(&case.id, trial_index, &trial.outcome);
            }
            Ok::<(), String>(())
        }
        .instrument(span)
        .await?;
    }
    Ok(())
}

/// Writes `transcript.jsonl` and `result.json` into `trial_dir`, creating it.
fn write_trial(trial_dir: &Path, trial: &trial::Trial) -> Result<(), String> {
    let write = |file_name: &str, text: String| {
        let file_path = trial_dir.join(file_name);
        fs::write(&file_path, text).map_err(|err| format!("{}: {err}", file_path.display()))
    };
    fs::create_dir_all(trial_dir).map_err(|err| format!("{}: {err}", trial_dir.display()))?;
    let transcript = trial.transcript.iter().map(|line| format!("{line}\n"));
    write("transcript.jsonl", transcript.collect())?;
    let mut result = serde_json::json!({"outcome": trial.outcome.as_str()});
    if let trial::Outcome::AgentFailed { error } = &trial.outcome {
        result["error"] = serde_json::Value::from(error.as_str());
    }
    write("result.json", format!("{result}\n"))
}
