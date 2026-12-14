//! `spook agent-eval run` on a case folder built in a temp dir from the docks pack, against the
//! model stub: what it prints, the run folder and span file it writes, and the case it leaves.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use cucumber::{given, then, when};
use serde_json::Value;

use crate::support::{copy_pack, create_fresh_dir};
use crate::World;

use super::ai_gm::{apply_model_env, start_model_stub, Reply};
use super::host;

const CASE_ID: &str = "docks_greeting";
const CLAIM_ROWAN: &str = r#"{"connection":"player:rowan","send":{"id":"r1","payload":{"kind":"claim","args":{"actor":"rowan"}}}}"#;
const ROWAN_SAYS_EVENING: &str = r#"{"connection":"player:rowan","send":{"id":"r2","payload":{"kind":"say","args":{"to":"session","text":"evening"}}}}"#;
const GM_SAY: &[(&str, &str)] = &[("say", r#"{"to":"session","text":"EVAL-SAY-FIXTURE"}"#)];

#[given(regex = r"^a case where (.+)$")]
fn a_case_where(world: &mut World, situation: String) {
    let claim_nobody = CLAIM_ROWAN.replace(r#""actor":"rowan""#, r#""actor":"nobody""#);
    let gm_status = r#"{"connection":"gm","send":{"id":"g1","payload":{"kind":"status"}}}"#;
    let (case_json, seats_lines) = match situation.as_str() {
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
    world.eval_dir = create_fresh_dir("eval-case");
    fs::rename(
        copy_pack("docks", "eval-case-pack"),
        world.eval_dir.join("pack"),
    )
    .unwrap_or_else(|err| panic!("move the pack: {err}"));
    let case_dir = world.eval_dir.join(CASE_ID);
    fs::create_dir(&case_dir).unwrap_or_else(|err| panic!("{}: {err}", case_dir.display()));
    fs::write(case_dir.join("case.json"), case_json).unwrap();
    fs::write(case_dir.join("seats.jsonl"), seats_lines.join("\n") + "\n").unwrap();
}

#[given(
    regex = r"^a model that (says a line and then ends its turn, in each of 2 trials|ends its turn|never answers)$"
)]
fn a_model_that(world: &mut World, behavior: String) {
    let replies = match behavior.as_str() {
        "ends its turn" => vec![Reply::Tools(&[])],
        "never answers" => vec![Reply::Hang],
        _ => [Reply::Tools(GM_SAY), Reply::Tools(&[])].repeat(2),
    };
    world.model_stub_port = start_model_stub(replies).0;
}

#[when(
    regex = r"^the operator runs agent-eval on the case with (\d+) trials?(?: and (the default timeout|a 1 second timeout))?$"
)]
fn the_operator_runs_agent_eval(world: &mut World, trial_count: String, timeout: String) {
    world.pack_files_before = read_case_files(&world.eval_dir);
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command
        .args(["agent-eval", "run", CASE_ID, "--out", "runs"])
        .args(["--trials", &trial_count])
        .current_dir(&world.eval_dir)
        .stdin(Stdio::null());
    if timeout == "a 1 second timeout" {
        command.args(["--timeout-secs", "1"]);
    }
    apply_model_env(&mut command, None);
    let model_url = format!("http://127.0.0.1:{}", world.model_stub_port);
    let output = command
        .env("SPOOK_GM_URL", model_url)
        .output()
        .unwrap_or_else(|err| panic!("spawn agent-eval: {err}"));
    world.exit_code = output.status.code();
    world.stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    world.stderr = String::from_utf8_lossy(&output.stderr).into_owned();
}

#[then(regex = r"^the run printed and kept (\d+) trials?, each (done|timed_out)$")]
fn the_run_printed_and_kept_trials(world: &mut World, trial_count: usize, outcome: String) {
    let printed: String = (1..=trial_count)
        .map(|trial_index| format!("{CASE_ID} trial {trial_index}: {outcome}\n"))
        .collect();
    assert_eq!(world.stdout, printed, "{}", world.stderr);
    let case_runs_dir = world.eval_dir.join("runs").join(CASE_ID);
    let mut trial_dirs: Vec<String> = fs::read_dir(&case_runs_dir)
        .unwrap_or_else(|err| panic!("{}: {err}", case_runs_dir.display()))
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    trial_dirs.sort();
    let expected_dirs: Vec<String> = (1..=trial_count).map(|index| index.to_string()).collect();
    assert_eq!(trial_dirs, expected_dirs);
    for trial_dir in trial_dirs {
        let result_path = case_runs_dir.join(trial_dir).join("result.json");
        let result = fs::read_to_string(&result_path).unwrap();
        assert_eq!(result.trim(), format!(r#"{{"outcome":"{outcome}"}}"#));
    }
}

#[then(
    expr = "each trial's transcript holds the world it started from, Rowan's speech, the GM's say and the host's reply to it"
)]
fn each_transcript_holds_the_gm_lines(world: &mut World) {
    let case_runs_dir = world.eval_dir.join("runs").join(CASE_ID);
    let mut start_worlds = Vec::new();
    for trial_index in [1, 2] {
        let transcript_path = case_runs_dir
            .join(trial_index.to_string())
            .join("transcript.jsonl");
        let text = fs::read_to_string(&transcript_path).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}: {line}")))
            .collect();
        assert!(
            lines.iter().all(|line| line["connection"] == "gm"),
            "{text}"
        );
        let find_reply = |sent: &Value| {
            let id = &sent["send"]["id"];
            lines
                .iter()
                .find(|line| line["get"]["reply_to"] == *id)
                .unwrap_or_else(|| panic!("no reply to {sent}\n{text}"))
        };
        let status = find_line(&lines, "send", "status", &text);
        let start_world = &find_reply(status)["get"]["payload"];
        start_worlds.push((
            start_world["state_rev"].clone(),
            start_world["world_time"].clone(),
        ));
        let speech = find_line(&lines, "get", "say", &text);
        assert_eq!(speech["get"]["payload"]["from"], "player:rowan", "{text}");
        assert_eq!(speech["get"]["payload"]["text"], "evening", "{text}");
        let gm_say = find_line(&lines, "send", "say", &text);
        assert_eq!(
            gm_say["send"]["payload"]["args"]["text"],
            "EVAL-SAY-FIXTURE"
        );
        let reply = find_reply(gm_say);
        assert_ne!(reply["get"]["payload"]["kind"], "refused", "{text}");
    }
    assert_eq!(start_worlds[0], start_worlds[1]);
}

/// The first line that `direction`, `send` or `get`, carries a payload of `kind`.
fn find_line<'a>(lines: &'a [Value], direction: &str, kind: &str, text: &str) -> &'a Value {
    lines
        .iter()
        .find(|line| line[direction]["payload"]["kind"] == kind)
        .unwrap_or_else(|| panic!("no {direction} {kind}\n{text}"))
}

#[then(expr = "the case and its pack are byte for byte as they were")]
fn the_case_and_its_pack_are_unchanged(world: &mut World) {
    assert!(read_case_files(&world.eval_dir) == world.pack_files_before);
}

/// Each file of the case folder and its pack, with its bytes.
fn read_case_files(eval_dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = host::read_files(&eval_dir.join(CASE_ID));
    files.extend(host::read_files(&eval_dir.join("pack")));
    files
}

#[then(
    expr = "the span file holds the case's eval_case span, an eval_trial span with its outcome inside it for each trial, and a gm_turn span inside each trial"
)]
fn the_span_file_holds_the_eval_spans(world: &mut World) {
    let logs_dir = world.eval_dir.join("logs");
    let span_paths: Vec<PathBuf> = fs::read_dir(&logs_dir)
        .unwrap_or_else(|err| panic!("{}: {err}", logs_dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let file_name = path.file_name().unwrap().to_string_lossy();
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
    let turns = find_spans_named("gm_turn");
    assert_eq!(turns.len(), 2, "{text}");
    assert!(
        turns.iter().all(|turn| has_parent(turn, "eval_trial")),
        "{text}"
    );
}

#[then(expr = "the run stopped on an error naming {string}")]
fn the_run_stopped_on_an_error_naming(world: &mut World, text: String) {
    let error_line = world.stderr.lines().last().unwrap_or_default();
    assert!(error_line.contains(&text), "{}", world.stderr);
    assert!(world.stdout.is_empty(), "{}", world.stdout);
}
