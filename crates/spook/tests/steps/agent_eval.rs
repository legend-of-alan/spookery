//! `spook agent-eval run` against the model stub: on a case folder built in a temp dir from the
//! docks pack, what it prints, the out folder and span file it writes, and the case it leaves, and
//! on every case shipped in `crates/agent-eval/cases`, that each runs to done.

use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use cucumber::{given, then, when};
use serde_json::Value;

use crate::support::{self, copy_pack, create_fresh_dir};
use crate::World;

use super::ai_gm::{apply_model_env, start_model_stub, Reply};
use super::host::{self, wait};

const CASE_ID: &str = "docks_greeting";
const CLAIM_ROWAN: &str = r#"{"connection":"player:rowan","send":{"id":"r1","payload":{"kind":"claim","args":{"actor":"rowan"}}}}"#;
const ROWAN_SAYS_EVENING: &str = r#"{"connection":"player:rowan","send":{"id":"r2","payload":{"kind":"say","args":{"to":"session","text":"evening"}}}}"#;
const GM_SAY: &[(&str, &str)] = &[("say", r#"{"to":"session","text":"EVAL-SAY-FIXTURE"}"#)];

#[given(regex = r"^a case where (.+)$")]
fn a_case_where(world: &mut World, situation: String) {
    let claim_nobody = CLAIM_ROWAN.replace(r#""actor":"rowan""#, r#""actor":"nobody""#);
    let gm_status = r#"{"connection":"gm","send":{"id":"g1","payload":{"kind":"status"}}}"#;
    let (case_json, player_lines) = match situation.as_str() {
        "Rowan says \"evening\" in the docks shop" => (
            r#"{"pack": "../pack", "gm_turns": 1}"#,
            vec![CLAIM_ROWAN, ROWAN_SAYS_EVENING],
        ),
        "a player claims an actor the pack does not have" => (
            r#"{"pack": "../pack", "gm_turns": 1}"#,
            vec![claim_nobody.as_str(), ROWAN_SAYS_EVENING],
        ),
        "gm_turns is 0" => (r#"{"pack": "../pack", "gm_turns": 0}"#, vec![CLAIM_ROWAN]),
        "a line is the GM's" => (r#"{"pack": "../pack", "gm_turns": 1}"#, vec![gm_status]),
        "the pack is missing" => (
            r#"{"pack": "../no_pack", "gm_turns": 1}"#,
            vec![CLAIM_ROWAN],
        ),
        other => panic!("unknown case situation {other}"),
    };
    world.agent_eval_dir = create_fresh_dir("eval-case");
    fs::rename(
        copy_pack("docks", "eval-case-pack"),
        world.agent_eval_dir.join("pack"),
    )
    .unwrap_or_else(|err| panic!("move the pack: {err}"));
    let case_dir = world.agent_eval_dir.join(CASE_ID);
    fs::create_dir(&case_dir).unwrap_or_else(|err| panic!("{}: {err}", case_dir.display()));
    fs::write(case_dir.join("case.json"), case_json).unwrap();
    fs::write(case_dir.join("seats.jsonl"), player_lines.join("\n") + "\n").unwrap();
}

#[given(
    regex = r"^a model that (says a line and then ends its turn, in each of 2 trials|never answers|ends every turn at once)$"
)]
fn a_model_that(world: &mut World, behavior: String) {
    let (port, stub_log) = match behavior.as_str() {
        "says a line and then ends its turn, in each of 2 trials" => {
            start_model_stub([Reply::Tools(GM_SAY), Reply::Tools(&[])].repeat(2))
        }
        "never answers" => start_model_stub([Reply::Hang]),
        "ends every turn at once" => start_model_stub(std::iter::repeat(Reply::Tools(&[]))),
        other => panic!("unknown model behavior {other}"),
    };
    world.model_stub_port = port;
    world.model_stub_log = Some(stub_log);
}

#[when(
    regex = r"^the operator runs agent-eval on the case with (\d+) trials?(?: and a (\d+) second timeout)?$"
)]
async fn the_operator_runs_the_case(world: &mut World, trial_count: String, timeout_secs: String) {
    world.case_files_before = read_case_files(&world.agent_eval_dir);
    run_cases(
        world,
        &[PathBuf::from(CASE_ID)],
        &trial_count,
        &timeout_secs,
    )
    .await;
}

#[when(
    regex = r"^the operator runs agent-eval on every shipped case with 1 trial and a (\d+) second timeout$"
)]
async fn the_operator_runs_every_shipped_case(world: &mut World, timeout_secs: String) {
    world.agent_eval_dir = create_fresh_dir("agent-eval-shipped");
    run_cases(world, &read_shipped_case_dirs(), "1", &timeout_secs).await;
}

/// The folder of every case in `crates/agent-eval/cases`, sorted by name.
fn read_shipped_case_dirs() -> Vec<PathBuf> {
    let crates_dir = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let cases_dir = crates_dir.join("agent-eval").join("cases");
    let mut case_dirs: Vec<PathBuf> = fs::read_dir(&cases_dir)
        .unwrap_or_else(|err| panic!("{}: {err}", cases_dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|case_dir| case_dir.is_dir())
        .collect();
    case_dirs.sort();
    case_dirs
}

/// Runs `spook agent-eval run` on `case_dirs` in the agent eval folder with `trial_count`
/// trials, `timeout_secs` unless empty, the model stub and `runs` as the out folder, and keeps
/// the case ids, its exit code and its output. It waits up to the wait limit for each trial
/// line, and again for the exit.
async fn run_cases(
    world: &mut World,
    case_dirs: &[PathBuf],
    trial_count: &str,
    timeout_secs: &str,
) {
    world.agent_eval_case_ids = (case_dirs.iter())
        .map(|case_dir| case_dir.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command
        .args(["agent-eval", "run"])
        .args(case_dirs)
        .args(["--out", "runs", "--trials", trial_count])
        .current_dir(&world.agent_eval_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !timeout_secs.is_empty() {
        command.args(["--timeout-secs", timeout_secs]);
    }
    apply_model_env(&mut command, None);
    let model_url = format!("http://127.0.0.1:{}", world.model_stub_port);
    let mut child = command
        .env("SPOOK_GM_URL", model_url)
        .spawn()
        .unwrap_or_else(|err| panic!("spawn agent-eval: {err}"));
    let (stdout, stderr) = (Arc::new(Mutex::new(String::new())), Arc::default());
    let drains = [
        support::drain(child.stdout.take().unwrap(), Arc::clone(&stdout)),
        support::drain(child.stderr.take().unwrap(), Arc::clone(&stderr)),
    ];
    let child_index = world.children.len();
    world.children.push(child);
    let child = &mut world.children[child_index];
    let mut printed_line_count = 0;
    let status = loop {
        let progress = wait::until("agent-eval to print a trial line or exit", async || {
            let exit_status =
                (child.try_wait()).unwrap_or_else(|err| panic!("wait agent-eval: {err}"));
            if let Some(status) = exit_status {
                return Ok(ControlFlow::Break(status));
            }
            let printed = support::read_text(&stdout);
            let line_count = printed.matches('\n').count();
            if line_count > printed_line_count {
                Ok(ControlFlow::Continue(line_count))
            } else {
                Err(printed)
            }
        })
        .await;
        match progress {
            ControlFlow::Break(status) => break status,
            ControlFlow::Continue(line_count) => printed_line_count = line_count,
        }
    };
    for drain in drains {
        drain.join().unwrap();
    }
    world.exit_code = status.code();
    world.stdout = support::read_text(&stdout);
    world.stderr = support::read_text(&stderr);
}

#[then(regex = r"^agent-eval printed and kept (\d+) trials? of each case, each (done|timed_out)$")]
fn the_command_printed_and_kept_trials(world: &mut World, trial_count: usize, outcome: String) {
    let case_ids = &world.agent_eval_case_ids;
    let printed: String = (case_ids.iter())
        .flat_map(|case_id| {
            let outcome = &outcome;
            (1..=trial_count)
                .map(move |trial_index| format!("{case_id} trial {trial_index}: {outcome}\n"))
        })
        .collect();
    assert_eq!(world.stdout, printed, "{}", world.stderr);
    let expected_indexes: Vec<String> = (1..=trial_count).map(|index| index.to_string()).collect();
    for case_id in case_ids {
        let case_out_dir = world.agent_eval_dir.join("runs").join(case_id);
        let mut trial_indexes: Vec<String> = fs::read_dir(&case_out_dir)
            .unwrap_or_else(|err| panic!("{}: {err}", case_out_dir.display()))
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        trial_indexes.sort();
        assert_eq!(trial_indexes, expected_indexes, "{case_id}");
        for trial_index in trial_indexes {
            let result_path = case_out_dir.join(trial_index).join("result.json");
            let result = fs::read_to_string(&result_path).unwrap();
            assert_eq!(
                result.trim(),
                format!(r#"{{"outcome":"{outcome}"}}"#),
                "{case_id}"
            );
        }
    }
}

#[then(
    expr = "each trial's transcript holds Rowan's speech, the GM's say and the host's reply to it"
)]
fn each_transcript_holds_the_gm_lines(world: &mut World) {
    for trial_index in [1, 2] {
        let (lines, text) = read_transcript(world, trial_index);
        let speech = find_line(&lines, "get", "say", &text);
        assert_eq!(speech["get"]["payload"]["from"], "player:rowan", "{text}");
        assert_eq!(speech["get"]["payload"]["text"], "evening", "{text}");
        let gm_say = find_line(&lines, "send", "say", &text);
        assert_eq!(
            gm_say["send"]["payload"]["args"]["text"],
            "EVAL-SAY-FIXTURE"
        );
        let reply = (lines.iter())
            .find(|line| line["get"]["reply_to"] == gm_say["send"]["id"])
            .unwrap_or_else(|| panic!("no reply to {gm_say}\n{text}"));
        assert_eq!(reply["get"]["payload"]["kind"], "say", "{text}");
        assert_eq!(
            reply["get"]["payload"]["text"], "EVAL-SAY-FIXTURE",
            "{text}"
        );
    }
}

#[then(
    expr = "the model was asked once, and the trial's transcript holds Rowan's speech and no GM say"
)]
fn the_model_was_asked_once(world: &mut World) {
    let stub_log = world.model_stub_log.as_ref().expect("a model stub");
    assert_eq!(stub_log.lock().unwrap().posts.len(), 1);
    let (lines, text) = read_transcript(world, 1);
    let speech = find_line(&lines, "get", "say", &text);
    assert_eq!(speech["get"]["payload"]["text"], "evening", "{text}");
    let gm_sends = lines
        .iter()
        .filter(|line| line["send"]["payload"]["kind"] == "say");
    assert_eq!(gm_sends.count(), 0, "{text}");
}

/// Trial `trial_index`'s transcript lines, and its text for failure messages.
fn read_transcript(world: &World, trial_index: u32) -> (Vec<Value>, String) {
    let transcript_path = (world.agent_eval_dir.join("runs").join(CASE_ID))
        .join(trial_index.to_string())
        .join("transcript.jsonl");
    let text = fs::read_to_string(&transcript_path).unwrap();
    let lines = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}: {line}")))
        .collect();
    (lines, text)
}

/// The first line that `direction`, `send` or `get`, carries a payload of `kind`.
fn find_line<'a>(
    lines: &'a [Value],
    direction: &str,
    kind: &str,
    transcript_text: &str,
) -> &'a Value {
    lines
        .iter()
        .find(|line| line[direction]["payload"]["kind"] == kind)
        .unwrap_or_else(|| panic!("no {direction} {kind}\n{transcript_text}"))
}

#[then(expr = "the case and its pack are byte for byte as they were")]
fn the_case_and_its_pack_are_unchanged(world: &mut World) {
    let case_files = read_case_files(&world.agent_eval_dir);
    assert_eq!(
        case_files, world.case_files_before,
        "the run wrote the case or its pack"
    );
}

/// Each file of the case folder and its pack, with its bytes.
fn read_case_files(work_dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = host::read_files(&work_dir.join(CASE_ID));
    files.extend(host::read_files(&work_dir.join("pack")));
    files
}

#[then(
    expr = "agent-eval's span file holds the case's eval_case span, an eval_trial span with its outcome inside it for each trial, and a gm_turn span inside each trial"
)]
fn the_span_file_holds_the_eval_spans(world: &mut World) {
    let logs_dir = world.agent_eval_dir.join("logs");
    let span_paths: Vec<PathBuf> = fs::read_dir(&logs_dir)
        .unwrap_or_else(|err| panic!("{}: {err}", logs_dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|span_path| {
            let file_name = span_path.file_name().unwrap().to_string_lossy();
            file_name.starts_with("agent-eval-") && file_name.ends_with(".spans.jsonl")
        })
        .collect();
    assert_eq!(span_paths.len(), 1, "{span_paths:?}");
    let text = fs::read_to_string(&span_paths[0]).unwrap();
    let spans: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}: {line}")))
        .collect();
    let find_spans_named = |span_name: &str| -> Vec<&Value> {
        (spans.iter())
            .filter(|span| span["span"]["name"] == span_name)
            .collect()
    };
    let has_parent = |span: &Value, parent_name: &str| {
        (span["spans"].as_array())
            .is_some_and(|parents| parents.iter().any(|parent| parent["name"] == parent_name))
    };
    let cases = find_spans_named("eval_case");
    assert_eq!(cases.len(), 1, "{text}");
    assert_eq!(cases[0]["span"]["spookery.case_id"], CASE_ID, "{text}");
    let trials = find_spans_named("eval_trial");
    let trial_indexes: Vec<&Value> = (trials.iter())
        .map(|trial| &trial["span"]["spookery.trial_index"])
        .collect();
    assert_eq!(trial_indexes, [1, 2], "{text}");
    for trial in &trials {
        assert_eq!(trial["span"]["spookery.outcome"], "done", "{text}");
        assert!(has_parent(trial, "eval_case"), "{text}");
    }
    let turn_trial_indexes: Vec<&Value> = find_spans_named("gm_turn")
        .into_iter()
        .map(|turn| {
            let parents = turn["spans"].as_array().expect("a gm_turn's parents");
            let trial = (parents.iter())
                .find(|parent| parent["name"] == "eval_trial")
                .unwrap_or_else(|| panic!("a gm_turn outside a trial\n{text}"));
            &trial["spookery.trial_index"]
        })
        .collect();
    assert_eq!(turn_trial_indexes, [1, 2], "{text}");
}

#[then(expr = "agent-eval stopped on an error naming {string}")]
fn the_command_stopped_on_an_error_naming(world: &mut World, text: String) {
    let error_line = world.stderr.lines().last().unwrap_or_default();
    assert!(error_line.contains(&text), "{}", world.stderr);
    assert!(world.stdout.is_empty(), "{}", world.stdout);
}
