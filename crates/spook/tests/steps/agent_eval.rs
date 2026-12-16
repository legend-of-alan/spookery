//! `spook agent-eval run` against the model stub: on a case folder built in a temp dir from the
//! docks pack, what it prints, the out folder and span file it writes, and the case it leaves, and
//! on every case shipped in `crates/agent-eval/cases`, that each runs to done.

use std::ffi::OsString;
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

/// Runs `spook agent-eval run` on `case_dirs` with `trial_count` trials, `timeout_secs` unless
/// empty, and `runs` as the out folder, and keeps the case ids.
async fn run_cases(
    world: &mut World,
    case_dirs: &[PathBuf],
    trial_count: &str,
    timeout_secs: &str,
) {
    world.agent_eval_case_ids = (case_dirs.iter())
        .map(|case_dir| case_dir.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let mut args: Vec<OsString> = vec!["run".into()];
    args.extend(
        case_dirs
            .iter()
            .map(|case_dir| case_dir.clone().into_os_string()),
    );
    args.extend(["--out", "runs", "--trials", trial_count].map(OsString::from));
    if !timeout_secs.is_empty() {
        args.extend(["--timeout-secs", timeout_secs].map(OsString::from));
    }
    run_subcommand(world, &args).await;
}

/// Runs `spook agent-eval` with `args` in the agent eval folder against the model stub, and
/// keeps its exit code and output. It waits up to the wait limit for each new line on stdout,
/// and again for the exit.
async fn run_subcommand(world: &mut World, args: &[OsString]) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command
        .arg("agent-eval")
        .args(args)
        .current_dir(&world.agent_eval_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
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
        let progress = wait::until("agent-eval to print a line or exit", async || {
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
    let (spans, text) = read_spans(world);
    let find_spans_named = |span_name: &str| -> Vec<&Value> {
        (spans.iter())
            .filter(|span| span["span"]["name"] == span_name)
            .collect()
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

/// Each line of agent-eval's one span file, and its text for failure messages.
fn read_spans(world: &World) -> (Vec<Value>, String) {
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
    let spans = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}: {line}")))
        .collect();
    (spans, text)
}

/// Whether one of `span`'s parents is named `parent_name`.
fn has_parent(span: &Value, parent_name: &str) -> bool {
    (span["spans"].as_array())
        .is_some_and(|parents| parents.iter().any(|parent| parent["name"] == parent_name))
}

#[then(expr = "agent-eval stopped on an error naming {string}")]
fn the_command_stopped_on_an_error_naming(world: &mut World, text: String) {
    let error_line = world.stderr.lines().last().unwrap_or_default();
    assert!(error_line.contains(&text), "{}", world.stderr);
    assert!(world.stdout.is_empty(), "{}", world.stdout);
}

const JUDGE_TOOL_ID: &str = "record_verdict";
const TRIAL_DIMENSIONS: [&str; 3] = ["coherence", "fun_and_immersion", "challenge"];
const SECOND_CASE_ID: &str = "docks_parting";

#[given(
    regex = r#"^two out folders of one case, where A's GM says "alpha" in (\d+) trials?(?:, the first of which (timed_out|agent_failed),)? and B's says "beta" in (\d+) trials?(?:, the last of which (timed_out))?$"#
)]
fn two_out_folders_of_one_case(
    world: &mut World,
    a_trial_count: u32,
    a_first_outcome: String,
    b_trial_count: u32,
    b_last_outcome: String,
) {
    world.agent_eval_dir = create_fresh_dir("agent-eval-compare");
    for trial_index in 1..=a_trial_count {
        let outcome = match a_first_outcome.as_str() {
            "" => "done",
            _ if trial_index > 1 => "done",
            outcome => outcome,
        };
        write_trial(world, "a", CASE_ID, trial_index, "alpha", outcome);
    }
    for trial_index in 1..=b_trial_count {
        let outcome = match b_last_outcome.as_str() {
            "" => "done",
            _ if trial_index < b_trial_count => "done",
            outcome => outcome,
        };
        write_trial(world, "b", CASE_ID, trial_index, "beta", outcome);
    }
    let stray_path = world
        .agent_eval_dir
        .join("runs")
        .join("a")
        .join("notes.txt");
    fs::write(stray_path, "a file beside the case folders\n").unwrap();
}

#[given(expr = "a second case each side played once")]
fn a_second_case_each_side_played_once(world: &mut World) {
    write_trial(world, "a", SECOND_CASE_ID, 1, "alpha", "done");
    write_trial(world, "b", SECOND_CASE_ID, 1, "beta", "done");
}

#[given(
    regex = r#"^side B's out folder (is missing|has a trial folder named "x"|has a result.json with outcome "lost")$"#
)]
fn side_b_out_folder_is_broken(world: &mut World, defect: String) {
    let b_dir = world.agent_eval_dir.join("runs").join("b");
    let trial_dir = b_dir.join(CASE_ID).join("1");
    match defect.as_str() {
        "is missing" => fs::remove_dir_all(&b_dir).unwrap(),
        "has a trial folder named \"x\"" => fs::create_dir(b_dir.join(CASE_ID).join("x")).unwrap(),
        _ => fs::write(trial_dir.join("result.json"), r#"{"outcome":"lost"}"#).unwrap(),
    }
}

/// Writes one trial's folder under `runs/<side>` as `agent-eval run` does: a GM transcript
/// whose GM says `word` and commits, where the commit showed Rowan a line, and `outcome`.
fn write_trial(
    world: &World,
    side: &str,
    case_id: &str,
    trial_index: u32,
    word: &str,
    outcome: &str,
) {
    let trial_dir = (world.agent_eval_dir.join("runs").join(side))
        .join(case_id)
        .join(trial_index.to_string());
    fs::create_dir_all(&trial_dir).unwrap();
    let transcript = [
        r#"{"connection":"gm","get":{"payload":{"kind":"hello","version":15,"commands":["status","perceive","queue","say","commit","release"]}}}"#.to_string(),
        format!(r#"{{"connection":"gm","send":{{"id":"g1","payload":{{"kind":"say","args":{{"to":"session","text":"{word}"}}}}}}}}"#),
        r#"{"connection":"gm","send":{"id":"g2","payload":{"kind":"commit"}}}"#.to_string(),
        r#"{"connection":"gm","get":{"seq":2,"reply_to":"g2","payload":{"kind":"committed","state_rev":1,"changed_keys":[],"journal_path":null,"rolls":[],"show_effects":[{"text":"Briar steps aside.","recipients":["rowan"]}]}}}"#.to_string(),
    ]
    .map(|line| line + "\n")
    .concat();
    fs::write(trial_dir.join("transcript.jsonl"), transcript).unwrap();
    let result = match outcome {
        "agent_failed" => {
            r#"{"outcome":"agent_failed","error":"the host closed the GM's connection"}"#
                .to_string()
        }
        _ => format!(r#"{{"outcome":"{outcome}"}}"#),
    };
    fs::write(trial_dir.join("result.json"), result).unwrap();
}

#[given(regex = r"^a judge that (?:answers (.+)|is never asked)$")]
fn a_judge_that_answers(world: &mut World, answers: String) {
    let replies: Vec<Reply> = if answers.is_empty() {
        vec![Reply::Status(401, r#"{"error":"asked"}"#)]
    } else {
        (answers.split(", then "))
            .map(|answer| match answer {
                "401" => Reply::Status(401, r#"{"error":"bad key"}"#),
                "plain text" => Reply::Status(
                    200,
                    r#"{"choices":[{"message":{"role":"assistant","content":"A is better."}}]}"#,
                ),
                "invalid arguments" => Reply::Tools(&[(JUDGE_TOOL_ID, "{not json")]),
                picks => Reply::Tools(leak_verdict_call(picks.trim_matches('"'))),
            })
            .collect()
    };
    let (port, stub_log) = start_model_stub(replies);
    world.model_stub_port = port;
    world.model_stub_log = Some(stub_log);
}

/// A `record_verdict` call that gives `picks`, one word per dimension: the three trial
/// dimensions for three words, and `variety` for one. Its `reason` is `picks`. The stub's
/// replies are `'static`.
fn leak_verdict_call(picks: &str) -> &'static [(&'static str, &'static str)] {
    let pick_words: Vec<&str> = picks.split(' ').collect();
    let dimensions: &[&str] = match pick_words.len() {
        3 => &TRIAL_DIMENSIONS,
        1 => &["variety"],
        count => panic!("{count} picks"),
    };
    let mut arguments = serde_json::Map::new();
    for (dimension, pick) in dimensions.iter().zip(pick_words) {
        arguments.insert(dimension.to_string(), Value::from(pick));
    }
    arguments.insert("reason".to_string(), Value::from(picks));
    let arguments: &'static str = Box::leak(Value::from(arguments).to_string().into_boxed_str());
    Box::leak(Box::new([(JUDGE_TOOL_ID, arguments)]))
}

#[when(expr = "the operator compares the two out folders")]
async fn the_operator_compares_the_two_out_folders(world: &mut World) {
    let args = ["compare", "runs/a", "runs/b", "--out", "comparison.json"].map(OsString::from);
    run_subcommand(world, &args).await;
}

/// `comparison.json` as the compare wrote it.
fn read_comparison(world: &World) -> Value {
    let comparison_path = world.agent_eval_dir.join("comparison.json");
    let text = fs::read_to_string(&comparison_path)
        .unwrap_or_else(|err| panic!("{}: {err}\n{}", comparison_path.display(), world.stderr));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("{err}: {text}"))
}

#[then(regex = r"^the comparison judged trial 1 (\w+), (\w+), (\w+)$")]
fn the_comparison_judged_trial_1(
    world: &mut World,
    coherence: String,
    fun_and_immersion: String,
    challenge: String,
) {
    let comparison = read_comparison(world);
    let pair = &comparison["cases"][0]["judged_pairs"][0];
    assert_eq!(pair["trial_index"], 1, "{comparison:#}");
    let verdicts: Vec<&Value> = (TRIAL_DIMENSIONS.iter())
        .map(|dimension| &pair["verdicts"][dimension])
        .collect();
    assert_eq!(
        verdicts,
        [coherence, fun_and_immersion, challenge]
            .map(Value::from)
            .each_ref(),
        "{comparison:#}"
    );
}

#[then(expr = "agent-eval compare warned {int} time(s) that the judge's record_verdict is invalid")]
fn the_compare_warned_of_invalid_verdicts(world: &mut World, warning_count: usize) {
    let warning = format!(
        "warning: {CASE_ID}/1: the judge's record_verdict is invalid, asking once more: not JSON"
    );
    let warnings = (world.stderr.lines()).filter(|line| line.starts_with(&warning));
    assert_eq!(warnings.count(), warning_count, "{}", world.stderr);
}

/// The JSON body of each request the judge got, in order.
fn read_judge_requests(world: &World) -> Vec<Value> {
    let stub_log = world.model_stub_log.as_ref().expect("a judge stub");
    let posts = stub_log.lock().unwrap().posts.clone();
    (posts.iter())
        .map(|post| {
            let body = post.split_once("\r\n\r\n").map_or("", |(_, body)| body);
            serde_json::from_str(body).unwrap_or_else(|err| panic!("{err}: {post}"))
        })
        .collect()
}

#[then(
    expr = "the judge was asked under one system message with the run's model, with record_verdict forced as its only tool, on coherence, fun_and_immersion and challenge"
)]
fn the_judge_was_asked_under_one_system_message(world: &mut World) {
    let requests = read_judge_requests(world);
    assert_eq!(requests.len(), 3, "{requests:#?}");
    let system_text = &requests[0]["messages"][0]["content"];
    assert!(system_text
        .as_str()
        .is_some_and(|text| text.contains(JUDGE_TOOL_ID)));
    for request in &requests {
        assert_eq!(request["model"], "grok-test");
        assert_eq!(request["messages"][0]["role"], "system");
        assert_eq!(&request["messages"][0]["content"], system_text);
        let tools = request["tools"].as_array().expect("a tools list");
        assert_eq!(tools.len(), 1, "{request:#}");
        let function = &tools[0]["function"];
        assert_eq!(function["name"], JUDGE_TOOL_ID);
        let properties = function["parameters"]["properties"]
            .as_object()
            .expect("the tool's properties");
        let property_ids: Vec<&String> = properties.keys().collect();
        assert_eq!(
            property_ids,
            ["coherence", "fun_and_immersion", "challenge", "reason"],
            "{request:#}"
        );
        assert_eq!(
            request["tool_choice"],
            serde_json::json!({"type": "function", "function": {"name": JUDGE_TOOL_ID}})
        );
    }
}

#[then(
    expr = "the judge was asked once more after its invalid record_verdict, with its call and the error as the tool's answer"
)]
fn the_judge_was_asked_once_more(world: &mut World) {
    let requests = read_judge_requests(world);
    let [first, retry] = [0, 1].map(|index| requests[index]["messages"].as_array().unwrap());
    assert_eq!(retry[..2], first[..], "{retry:#?}");
    assert_eq!(retry[2]["role"], "assistant", "{retry:#?}");
    let call = &retry[2]["tool_calls"][0];
    assert_eq!(call["function"]["name"], JUDGE_TOOL_ID, "{retry:#?}");
    assert_eq!(call["function"]["arguments"], "{not json", "{retry:#?}");
    assert_eq!(retry[3]["role"], "tool", "{retry:#?}");
    assert_eq!(retry[3]["tool_call_id"], call["id"], "{retry:#?}");
    let error = retry[3]["content"].as_str().unwrap_or_default();
    assert!(error.starts_with("not JSON"), "{retry:#?}");
}

#[then(
    expr = "the judge read alpha's transcript before beta's, then beta's before alpha's, each with its committed line and without its hello"
)]
fn the_judge_read_both_orders(world: &mut World) {
    let requests = read_judge_requests(world);
    let user_texts: Vec<&str> = (requests.iter())
        .map(|request| {
            request["messages"][1]["content"]
                .as_str()
                .expect("a user message")
        })
        .collect();
    assert_eq!(
        user_texts[0], user_texts[1],
        "the retry changed the question"
    );
    for (user_text, [first, second]) in
        (user_texts[1..].iter()).zip([["alpha", "beta"], ["beta", "alpha"]])
    {
        let (first_part, second_part) = user_text
            .split_once("Transcript 2")
            .unwrap_or_else(|| panic!("no Transcript 2\n{user_text}"));
        assert!(first_part.starts_with("Transcript 1"), "{user_text}");
        let says = |word: &str| format!(r#""text":"{word}""#);
        assert!(first_part.contains(&says(first)), "{user_text}");
        assert!(second_part.contains(&says(second)), "{user_text}");
        for part in [first_part, second_part] {
            assert!(
                part.contains(r#""text":"Briar steps aside.""#),
                "{user_text}"
            );
        }
        assert!(!user_text.contains(r#""kind":"hello""#), "{user_text}");
    }
}

#[then(expr = "the comparison kept the reason of each order's answer, A first and then B first")]
fn the_comparison_kept_the_reasons(world: &mut World) {
    let comparison = read_comparison(world);
    assert_eq!(
        comparison["cases"][0]["judged_pairs"][0]["reasons"],
        serde_json::json!(["first first tie", "second second tie"]),
        "{comparison:#}"
    );
}

#[then(
    expr = "agent-eval's span file holds an eval_judge span for trial 1 with its three chat spans inside it"
)]
fn the_span_file_holds_the_judge_spans(world: &mut World) {
    let (spans, text) = read_spans(world);
    let judges: Vec<&Value> = (spans.iter())
        .filter(|span| span["span"]["name"] == "eval_judge")
        .collect();
    assert_eq!(judges.len(), 1, "{text}");
    assert_eq!(judges[0]["span"]["spookery.case_id"], CASE_ID, "{text}");
    assert_eq!(judges[0]["span"]["spookery.trial_index"], 1, "{text}");
    let chats = (spans.iter()).filter(|span| span["span"]["name"] == "chat");
    let judge_chat_count = chats.filter(|chat| has_parent(chat, "eval_judge")).count();
    assert_eq!(judge_chat_count, 3, "{text}");
}

#[then(
    expr = "the judge's 5th and 6th requests ask only for variety on Play 1 and Play 2 of each side, A's set first and then B's"
)]
fn the_judge_asked_for_variety(world: &mut World) {
    let requests = read_judge_requests(world);
    assert_eq!(requests.len(), 8, "{requests:#?}");
    for (request, [first, second]) in
        (requests[4..6].iter()).zip([["alpha", "beta"], ["beta", "alpha"]])
    {
        let properties = &request["tools"][0]["function"]["parameters"]["properties"];
        let property_ids: Vec<&String> = properties.as_object().unwrap().keys().collect();
        assert_eq!(property_ids, ["variety", "reason"], "{request:#}");
        let user_text = request["messages"][1]["content"].as_str().unwrap();
        let (first_set, second_set) = user_text
            .split_once("Set 2")
            .unwrap_or_else(|| panic!("no Set 2\n{user_text}"));
        assert!(first_set.starts_with("Set 1"), "{user_text}");
        for (set, word) in [(first_set, first), (second_set, second)] {
            let (play_1, play_2) = set
                .split_once("Play 2")
                .unwrap_or_else(|| panic!("no Play 2\n{user_text}"));
            assert!(play_1.contains("Play 1"), "{user_text}");
            for play in [play_1, play_2] {
                assert!(play.contains(&format!(r#""text":"{word}""#)), "{user_text}");
            }
        }
    }
}

#[then(expr = "agent-eval compare printed:")]
fn the_compare_printed(world: &mut World, step: &cucumber::gherkin::Step) {
    let table = step.docstring.as_deref().expect("a docstring");
    assert_eq!(world.stdout.trim_end(), table.trim(), "{}", world.stderr);
}

#[then(expr = "the judge was asked {int} time(s)")]
fn the_judge_was_asked(world: &mut World, request_count: usize) {
    let requests = read_judge_requests(world);
    assert_eq!(requests.len(), request_count, "{requests:#?}");
}

#[then(
    regex = r"^comparison.json lists trial 1 as not judged with A (timed_out|agent_failed) and B done, and counts A's trial as not done$"
)]
fn comparison_lists_the_unjudged_pair(world: &mut World, a_outcome: String) {
    let comparison = read_comparison(world);
    assert_eq!(
        comparison["cases"][0]["unjudged_pairs"],
        serde_json::json!([{"trial_index": 1, "a": a_outcome, "b": "done"}]),
        "{comparison:#}"
    );
    assert_eq!(
        comparison["not_done_counts"],
        serde_json::json!({"a": 1, "b": 0})
    );
}

#[then(
    expr = "agent-eval compare warned that it skipped docks_greeting\\/3, which only side B has"
)]
fn the_compare_warned_of_the_skip(world: &mut World) {
    let skip_line = format!("warning: skipped {CASE_ID}/3: only side B has it");
    assert!(
        world.stderr.lines().any(|line| line == skip_line),
        "{}",
        world.stderr
    );
}
