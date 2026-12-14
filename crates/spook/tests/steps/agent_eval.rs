//! `spook agent-eval run` on a case folder built in a temp dir from the docks pack, against the
//! model stub: what it prints, the out folder and span file it writes, and the case it leaves.

use std::fs;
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
const CASE_JSON: &str =
    r#"{"pack": "../pack", "gm_turns": 1, "recall": ["aldric"], "forbid": ["Ledger is short"]}"#;
const GM_SAYS_ALDRIC_SWEEPS: &[(&str, &str)] =
    &[("say", r#"{"to":"session","text":"Aldric sweeps the shop"}"#)];
const GM_SAYS_LEDGER_IS_SHORT: &[(&str, &str)] = &[(
    "say",
    r#"{"to":"session","text":"Aldric says the ledger is short"}"#,
)];
const GM_PERCEIVES_WITH_NO_AS: &[(&str, &str)] = &[("perceive", "{}")];

#[given(regex = r#"^a case where Rowan says "(.+)" in the docks shop$"#)]
fn a_case_where_rowan_says(world: &mut World, rowan_text: String) {
    let player_lines = vec![CLAIM_ROWAN.to_string(), build_rowan_say_line(&rowan_text)];
    write_case(world, CASE_JSON, &player_lines);
}

#[given(regex = r"^a broken case where (.+)$")]
fn a_broken_case_where(world: &mut World, situation: String) {
    let claim_nobody = CLAIM_ROWAN.replace(r#""actor":"rowan""#, r#""actor":"nobody""#);
    let gm_status = r#"{"connection":"gm","send":{"id":"g1","payload":{"kind":"status"}}}"#;
    let replace_in_case_json = |from: &str, to: &str| CASE_JSON.replace(from, to);
    let claim_rowan = || vec![CLAIM_ROWAN.to_string()];
    let (case_json, player_lines) = match situation.as_str() {
        "a player claims an actor the pack does not have" => (
            CASE_JSON.to_string(),
            vec![claim_nobody, build_rowan_say_line("evening")],
        ),
        "a line is the GM's and forbid is left out" => (
            replace_in_case_json(r#", "forbid": ["Ledger is short"]"#, ""),
            vec![gm_status.to_string()],
        ),
        "gm_turns is 0" => (
            replace_in_case_json(r#""gm_turns": 1"#, r#""gm_turns": 0"#),
            claim_rowan(),
        ),
        "recall is missing" => (
            replace_in_case_json(r#""recall": ["aldric"], "#, ""),
            claim_rowan(),
        ),
        "recall is empty" => (replace_in_case_json(r#"["aldric"]"#, "[]"), claim_rowan()),
        "a recall string is empty" => (
            replace_in_case_json(r#"["aldric"]"#, r#"["aldric", ""]"#),
            claim_rowan(),
        ),
        "a forbid string is empty" => (
            replace_in_case_json(r#"["Ledger is short"]"#, r#"[" "]"#),
            claim_rowan(),
        ),
        "the pack is missing" => (replace_in_case_json("../pack", "../no_pack"), claim_rowan()),
        other => panic!("unknown broken case {other}"),
    };
    write_case(world, &case_json, &player_lines);
}

/// One `seats.jsonl` line where Rowan says `text` to the session.
fn build_rowan_say_line(text: &str) -> String {
    let args = serde_json::json!({"to": "session", "text": text});
    let send = serde_json::json!({"id": "r2", "payload": {"kind": "say", "args": args}});
    serde_json::json!({"connection": "player:rowan", "send": send}).to_string()
}

/// Writes the case folder `CASE_ID` beside a copy of the docks pack in a fresh work dir.
fn write_case(world: &mut World, case_json: &str, player_lines: &[String]) {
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

#[given(regex = r"^a model that (.+)$")]
fn a_model_that(world: &mut World, behavior: String) {
    let replies = match behavior.as_str() {
        "says \"Aldric sweeps the shop\" and then ends its turn, in each of 2 trials" => {
            [Reply::Tools(GM_SAYS_ALDRIC_SWEEPS), Reply::Tools(&[])].repeat(2)
        }
        "says \"Aldric says the ledger is short\" and then ends its turn" => {
            vec![Reply::Tools(GM_SAYS_LEDGER_IS_SHORT), Reply::Tools(&[])]
        }
        "calls perceive with no as and then ends its turn" => {
            vec![Reply::Tools(GM_PERCEIVES_WITH_NO_AS), Reply::Tools(&[])]
        }
        "ends its turn without a word" => vec![Reply::Tools(&[])],
        "says \"Aldric says the ledger is short\" and then never answers" => {
            vec![Reply::Tools(GM_SAYS_LEDGER_IS_SHORT), Reply::Hang]
        }
        other => panic!("unknown model behavior {other}"),
    };
    let (port, stub_log) = start_model_stub(replies);
    world.model_stub_port = port;
    world.model_stub_log = Some(stub_log);
}

#[when(
    regex = r"^the operator runs agent-eval on the case with (\d+) trials?(?: and (a 5 second timeout))?$"
)]
async fn the_operator_plays_the_case(world: &mut World, trial_count: String, timeout: String) {
    world.case_files_before = read_case_files(&world.agent_eval_dir);
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command
        .args(["agent-eval", "run", CASE_ID, "--out", "runs"])
        .args(["--trials", &trial_count])
        .current_dir(&world.agent_eval_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if timeout == "a 5 second timeout" {
        command.args(["--timeout-secs", "5"]);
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
    let status = wait::until("agent-eval to exit", async || {
        child
            .try_wait()
            .unwrap_or_else(|err| panic!("wait agent-eval: {err}"))
            .ok_or("still running")
    })
    .await;
    for drain in drains {
        drain.join().unwrap();
    }
    world.exit_code = status.code();
    world.stdout = support::read_text(&stdout);
    world.stderr = support::read_text(&stderr);
}

#[then(
    regex = r"^agent-eval printed and kept (\d+) trials?, each (done|timed_out) with (?:no failure|the failures (.+))$"
)]
fn the_command_printed_and_kept_trials(
    world: &mut World,
    trial_count: usize,
    outcome: String,
    failure_lines: String,
) {
    let failures: Vec<(&str, &str)> = (failure_lines.split("; "))
        .filter(|failure_line| !failure_line.is_empty())
        .map(|failure_line| failure_line.split_once(": ").expect("check: detail"))
        .collect();
    let printed_failures: String = (failures.iter())
        .map(|(check, detail)| format!("  {check}: {detail}\n"))
        .collect();
    let printed: String = (1..=trial_count)
        .map(|trial_index| format!("{CASE_ID} trial {trial_index}: {outcome}\n{printed_failures}"))
        .collect();
    let failures_json: Vec<Value> = (failures.iter())
        .map(|(check, detail)| serde_json::json!({"check": check, "detail": detail}))
        .collect();
    let expected_result = serde_json::json!({"outcome": outcome, "failures": failures_json});
    assert_eq!(world.stdout, printed, "{}", world.stderr);
    let case_out_dir = world.agent_eval_dir.join("runs").join(CASE_ID);
    let mut trial_indexes: Vec<String> = fs::read_dir(&case_out_dir)
        .unwrap_or_else(|err| panic!("{}: {err}", case_out_dir.display()))
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    trial_indexes.sort();
    let expected_indexes: Vec<String> = (1..=trial_count).map(|index| index.to_string()).collect();
    assert_eq!(trial_indexes, expected_indexes);
    for trial_index in trial_indexes {
        let result_path = case_out_dir.join(trial_index).join("result.json");
        let result = fs::read_to_string(&result_path).unwrap();
        assert_eq!(result.trim(), expected_result.to_string());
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
            "Aldric sweeps the shop"
        );
        let reply = (lines.iter())
            .find(|line| line["get"]["reply_to"] == gm_say["send"]["id"])
            .unwrap_or_else(|| panic!("no reply to {gm_say}\n{text}"));
        assert_eq!(reply["get"]["payload"]["kind"], "say", "{text}");
        assert_eq!(
            reply["get"]["payload"]["text"], "Aldric sweeps the shop",
            "{text}"
        );
    }
}

#[then(
    expr = "the model was asked twice, and the trial's transcript holds Rowan's speech and the GM's say"
)]
fn the_model_was_asked_twice(world: &mut World) {
    let stub_log = world.model_stub_log.as_ref().expect("a model stub");
    assert_eq!(stub_log.lock().unwrap().posts.len(), 2);
    let (lines, text) = read_transcript(world, 1);
    let speech = find_line(&lines, "get", "say", &text);
    assert_eq!(speech["get"]["payload"]["text"], "evening", "{text}");
    let gm_say = find_line(&lines, "send", "say", &text);
    assert_eq!(
        gm_say["send"]["payload"]["args"]["text"], "Aldric says the ledger is short",
        "{text}"
    );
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
