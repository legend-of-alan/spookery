use spookery_engine::testing::replay_world;
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use cucumber::{given, then, when};
use spookery::agent::CompletionError;
use spookery_model::http_model::{HttpModel, Settings, MODEL_CALL_TIMEOUT, RETRY_BACKOFF};

use crate::support::{self, copy_pack};
use crate::World;

use super::ai_gm_loop::{advance_until_player_text, list_turn_observations, read_newest_round};
use super::host::{self, wait};
use super::scripted_gm::{
    find_ai_gm, render_completion, start_ai_gm, start_ai_gm_at, stop_ai_gm, AiGm, DroppingProxy,
    ScriptedModel, StubLog, HOLD,
};
use super::speech;

#[when(expr = "the operator runs ai-gm with an extra argument")]
async fn the_operator_runs_with_an_extra_argument(world: &mut World) {
    let (listener, addr) = bind_free_listener();
    world.listeners = vec![listener];
    host::run(world, &["ai-gm", "extra", "--addr", &addr]).await;
}

#[when(expr = "the operator runs ai-gm with nothing listening")]
fn the_operator_runs_with_nothing_listening(world: &mut World) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command.args(["ai-gm", "--addr", "127.0.0.1:1"]);
    command.current_dir(env!("CARGO_TARGET_TMPDIR"));
    apply_model_env(&mut command, None);
    let output = command
        .output()
        .unwrap_or_else(|err| panic!("spawn ai-gm: {err}"));
    world.exit_code = output.status.code();
    world.stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    world.stderr = String::from_utf8_lossy(&output.stderr).into_owned();
}

#[when(expr = "the operator runs ai-gm without {string}")]
fn the_operator_runs_without(world: &mut World, var: String) {
    let (listener, addr) = bind_free_listener();
    let listeners = [listener];
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command.args(["ai-gm", "--addr", &addr]);
    command.current_dir(env!("CARGO_TARGET_TMPDIR"));
    apply_model_env(&mut command, Some(&var));
    let output = command
        .output()
        .unwrap_or_else(|err| panic!("spawn ai-gm: {err}"));
    world.exit_code = output.status.code();
    world.stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    world.stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    world.is_ai_gm_dialed = has_accepted_any(&listeners);
}

#[then(expr = "stderr names {string} as unset")]
fn stderr_names_as_unset(world: &mut World, var: String) {
    assert!(
        world.stderr.contains(&format!("{var} is unset")),
        "{}",
        world.stderr
    );
}

#[then(expr = "the listener accepted no connection")]
fn the_listener_accepted_no_connection(world: &mut World) {
    assert!(!world.is_ai_gm_dialed, "{}", world.stderr);
}

#[then(expr = "nothing was dialed")]
fn nothing_was_dialed(world: &mut World) {
    if has_accepted_any(&world.listeners) {
        panic!("ai-gm dialed");
    }
}

#[when(expr = "the AI GM is pointed at a game port")]
async fn the_gm_is_pointed_at_a_game_port(world: &mut World) {
    let (listener, addr) = bind_free_listener();
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command
        .args(["ai-gm", "--addr", &addr])
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .stdin(Stdio::null());
    apply_model_env(&mut command, None);
    let child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|err| panic!("spawn ai-gm: {err}"));
    world.children.push(child);
    wait::until(&format!("a dial on {addr}"), async || {
        match listener.accept() {
            Ok(_) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => Err("no dial"),
            Err(err) => panic!("accept: {err}"),
        }
    })
    .await;
    world.is_ai_gm_dialed = true;
}

#[then(expr = "the AI GM dialed that address")]
fn the_gm_dialed_that_address(world: &mut World) {
    assert!(world.is_ai_gm_dialed);
}

#[when(
    expr = "play and the AI GM and a stub run a speech turn, a travel's narration turn, and another speech turn"
)]
async fn play_the_gm_and_a_stub_run_three_turns(world: &mut World) {
    run_three_turns(world, &[]).await;
}

#[when(
    regex = r"^play and the AI GM and a stub run a speech turn, a travel's narration turn, and another speech turn, with the OTLP endpoint set to (a stub collector|a collector that never answers|a collector that redirects|a malformed URL)$"
)]
async fn play_the_gm_and_a_stub_run_three_turns_with_an_otlp_endpoint(
    world: &mut World,
    endpoint: String,
) {
    let reply = match endpoint.as_str() {
        "a stub collector" => Reply::Status(200, ""),
        "a collector that never answers" => Reply::Hang,
        "a collector that redirects" => {
            let (target_port, target_log) =
                start_model_stub(std::iter::repeat(Reply::Status(200, "")));
            world.redirect_target_log = Some(target_log);
            Reply::RedirectCrossOrigin(target_port)
        }
        _ => {
            let endpoint = "http://otel-user:fake-secret@not a url";
            run_three_turns(world, &[("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint)]).await;
            return;
        }
    };
    let (port, collector_log) = start_model_stub(std::iter::repeat(reply));
    world.collector_log = Some(collector_log);
    let endpoint = format!("http://127.0.0.1:{port}");
    let otlp_env = [
        ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_TIMEOUT", "60000"),
    ];
    run_three_turns(world, &otlp_env).await;
}

/// Runs `spook ai-gm` on a stub model beside a host and `spook play`, with `env` set. It runs a
/// speech turn, a travel's narration turn, and another speech turn, then stops the host and waits
/// for the AI GM to exit on its own.
async fn run_three_turns(world: &mut World, env: &[(&str, &str)]) {
    let pack = copy_pack("docks", "host-stub");
    let (stub_port, stub_log) = start_model_stub(std::iter::repeat(Reply::Tools(&[])));
    host::serve_in_process(world, &pack).await;
    let addr = host::read_game_addr(world);
    world.ai_gm_dir = support::create_fresh_dir("ai-gm-stub");
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command
        .args(["ai-gm", "--addr", &addr])
        .current_dir(&world.ai_gm_dir)
        .stdin(Stdio::null());
    apply_model_env(&mut command, None);
    command.envs(env.iter().copied());
    let mut ai_gm = command
        .env("SPOOK_GM_URL", format!("http://127.0.0.1:{stub_port}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|err| panic!("spawn ai-gm: {err}"));
    let ai_gm_stdout = Arc::new(Mutex::new(String::new()));
    let ai_gm_stderr = Arc::new(Mutex::new(String::new()));
    support::drain(ai_gm.stdout.take().unwrap(), Arc::clone(&ai_gm_stdout));
    support::drain(ai_gm.stderr.take().unwrap(), Arc::clone(&ai_gm_stderr));
    let ai_gm_index = world.children.len();
    world.children.push(ai_gm);
    wait::text_after(&ai_gm_stderr, 0, "listening").await;
    let mut play = super::process::spawn_play(&addr, "rowan", &[]);
    wait::text_after(&play.stdout, 0, "Docks Shop").await;
    world.round_index_before = replay_world(&pack).round_index;
    let mut play_in = play.stdin.take().unwrap();
    writeln!(play_in, "say hello").unwrap();
    play_in.flush().unwrap();
    wait_stub(&stub_log, 1, 0).await;
    wait::until("the speech turn to end", async || {
        let ended = list_log_dir_files(world, ".log").iter().any(|log_path| {
            fs::read_to_string(log_path)
                .unwrap_or_default()
                .contains("GM turn ended")
        });
        ended
            .then_some(())
            .ok_or("the speech turn is still running")
    })
    .await;
    world.round_index_after_speech = replay_world(&pack).round_index;
    let offset = support::read_text(&play.stdout).len();
    writeln!(play_in, "travel docks_street").unwrap();
    play_in.flush().unwrap();
    wait::text_after(&play.stdout, offset, "Your action is queued.").await;
    host::run_heartbeat(world).await;
    wait::text_after(&play.stdout, offset, "You are in Docks Street.").await;
    let offset = support::read_text(&play.stdout).len();
    writeln!(play_in, "look").unwrap();
    play_in.flush().unwrap();
    wait::text_after(&play.stdout, offset, "Exits:").await;
    world.round_index_after_travel = replay_world(&pack).round_index;
    wait_stub(&stub_log, 2, 0).await;
    writeln!(play_in, "say goodbye").unwrap();
    play_in.flush().unwrap();
    wait_stub(&stub_log, 3, 0).await;
    drop(play_in);
    drop(play);
    host::stop(world);
    let ai_gm = &mut world.children[ai_gm_index];
    let status = wait::until("the AI GM to exit", async || {
        ai_gm
            .try_wait()
            .unwrap_or_else(|err| panic!("wait ai-gm: {err}"))
            .ok_or("still running")
    })
    .await;
    world.exit_code = status.code();
    world.ai_gm_stdout = support::read_text(&ai_gm_stdout);
    world.stderr = support::read_text(&ai_gm_stderr);
    world.pack = Some(pack);
}

#[then(
    expr = "the span file holds a gm_turn span for each turn, each with a chat span inside and the world time it started at"
)]
fn the_span_file_holds_a_turn_span_for_each_turn(world: &mut World) {
    let lines = fs::read_to_string(find_log_dir_file(world, ".spans.jsonl"))
        .unwrap_or_else(|err| panic!("read span file: {err}"));
    let spans: Vec<serde_json::Value> = lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}: {line}")))
        .collect();
    let find_spans_named = |span_name: &str| -> Vec<&serde_json::Value> {
        spans
            .iter()
            .filter(|span| span["span"]["name"] == span_name)
            .collect()
    };
    let turns = find_spans_named("gm_turn");
    let causes: Vec<&serde_json::Value> = turns
        .iter()
        .map(|turn| &turn["span"]["spookery.turn_cause"])
        .collect();
    assert_eq!(causes, ["Speech", "Round", "Speech"], "{lines}");
    let start_ticks: Vec<u64> = turns
        .iter()
        .map(|turn| {
            turn["span"]["spookery.world_time"]
                .as_u64()
                .unwrap_or_else(|| panic!("{lines}"))
        })
        .collect();
    assert!(start_ticks[1] > start_ticks[0], "{lines}");
    assert_eq!(start_ticks[2], start_ticks[1], "{lines}");
    for turn in &turns {
        assert_eq!(turn["span"]["spookery.role"], "gm", "{lines}");
        assert_eq!(turn["span"]["spookery.model_call_count"], 1, "{lines}");
    }
    let chats = find_spans_named("chat");
    assert_eq!(chats.len(), 3, "{lines}");
    for chat in chats {
        let parents = chat["spans"]
            .as_array()
            .unwrap_or_else(|| panic!("no spans list: {lines}"));
        assert!(
            parents.iter().any(|parent| parent["name"] == "gm_turn"),
            "{lines}"
        );
        assert_eq!(chat["span"]["gen_ai.operation.name"], "chat", "{lines}");
        assert_eq!(chat["span"]["gen_ai.request.model"], "grok-test", "{lines}");
        assert_eq!(chat["span"]["gen_ai.usage.input_tokens"], 120, "{lines}");
        assert_eq!(chat["span"]["gen_ai.usage.output_tokens"], 7, "{lines}");
    }
}

#[then(expr = "the collector got the gm_turn and chat spans as protobuf, without their events")]
fn the_collector_got_the_spans(world: &mut World) {
    let collector_log = world.collector_log.as_ref().expect("a stub collector");
    let posts = collector_log.lock().unwrap().posts.join("\n");
    assert!(posts.starts_with("POST /v1/traces "), "{posts}");
    assert!(
        posts
            .to_ascii_lowercase()
            .contains("content-type: application/x-protobuf"),
        "{posts}"
    );
    assert!(posts.contains("gm_turn"), "{posts}");
    assert_eq!(posts.matches("spookery.turn_cause").count(), 3, "{posts}");
    assert_eq!(posts.matches("gen_ai.request.model").count(), 3, "{posts}");
    for event in ["model call answered", "GM turn ended"] {
        assert!(!posts.contains(event), "{event} in {posts}");
    }
}

#[then(expr = "the AI GM did not follow the collector's redirect")]
fn the_gm_did_not_follow_the_redirect(world: &mut World) {
    let collector_log = world.collector_log.as_ref().expect("a stub collector");
    let posts = collector_log.lock().unwrap().posts.join("\n");
    assert!(posts.starts_with("POST /v1/traces "), "{posts}");
    let target_log = world
        .redirect_target_log
        .as_ref()
        .expect("a redirect target");
    let target_posts = &target_log.lock().unwrap().posts;
    assert!(target_posts.is_empty(), "{target_posts:?}");
}

#[then(
    regex = r"^the AI GM log holds one warning (naming the OTLP endpoint but not its value, beside its span file|that the OTLP exporter shutdown failed)$"
)]
fn the_log_holds_one_warning(world: &mut World, warning: String) {
    let log = fs::read_to_string(find_log_dir_file(world, ".log"))
        .unwrap_or_else(|err| panic!("read log: {err}"));
    let warnings: Vec<&str> = log.lines().filter(|line| line.contains(" WARN ")).collect();
    assert_eq!(warnings.len(), 1, "{log}");
    let expected_text = match warning.as_str() {
        "naming the OTLP endpoint but not its value, beside its span file" => {
            "OTEL_EXPORTER_OTLP_ENDPOINT"
        }
        _ => "OTLP exporter shutdown failed",
    };
    assert!(warnings[0].contains(expected_text), "{log}");
    assert!(!log.contains("fake-secret"), "{log}");
    if warning.ends_with("beside its span file") {
        find_log_dir_file(world, ".spans.jsonl");
    }
}

/// The AI GM's files under `logs/` whose name ends in `suffix`, none before `logs/` exists.
fn list_log_dir_files(world: &World, suffix: &str) -> Vec<PathBuf> {
    fs::read_dir(world.ai_gm_dir.join("logs"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|file_path| {
            let file_name = file_path.file_name().unwrap_or_default().to_string_lossy();
            file_name.starts_with("ai-gm-") && file_name.ends_with(suffix)
        })
        .collect()
}

/// The AI GM's one file under `logs/` whose name ends in `suffix`.
fn find_log_dir_file(world: &World, suffix: &str) -> PathBuf {
    let file_paths = list_log_dir_files(world, suffix);
    assert_eq!(file_paths.len(), 1, "{file_paths:?}");
    file_paths.into_iter().next().unwrap()
}

#[then(expr = "the speech played no round")]
fn the_speech_played_no_round(world: &mut World) {
    assert_eq!(world.round_index_after_speech, world.round_index_before);
}

#[then(expr = "the travel played one round")]
fn the_travel_played_one_round(world: &mut World) {
    assert_eq!(
        world.round_index_after_travel,
        world.round_index_after_speech + 1
    );
}

#[then(expr = "the AI GM printed nothing to stdout")]
fn stdout_stayed_empty(world: &mut World) {
    assert!(world.ai_gm_stdout.is_empty(), "{}", world.ai_gm_stdout);
}

#[given(expr = "a docks session with the scripted AI GM and a claimed PC")]
async fn a_docks_session_with_the_scripted_gm_and_a_claimed_pc(world: &mut World) {
    let pack = copy_pack("docks", "host-turns");
    host::serve_in_process(world, &pack).await;
    world.ai_gm = Some(start_ai_gm(world, world.model.clone()).await);
    host::claim_rowan(world, &pack).await;
    world.world_time_before_ticks = replay_world(&pack).world_time;
    world.pack = Some(pack);
}

/// The AI GM connects through a proxy whose connections a step can drop.
#[given(
    expr = "a docks session with the scripted AI GM behind a proxy that can drop, and a claimed PC"
)]
async fn a_docks_session_behind_a_proxy(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-proxy");
    host::serve_in_process(world, &pack).await;
    put_behind_a_proxy(world, pack).await;
}

/// Like the session above, but the host is served in this process, on a paused clock.
#[given(
    expr = "a docks session served in this process with the scripted AI GM behind a proxy that can drop, and a claimed PC"
)]
async fn a_docks_session_served_in_this_process_behind_a_proxy(world: &mut World) {
    let pack = copy_pack("docks", "ai-gm-proxy-in-process");
    host::serve_in_process(world, &pack).await;
    put_behind_a_proxy(world, pack).await;
}

async fn put_behind_a_proxy(world: &mut World, pack: PathBuf) {
    let proxy = DroppingProxy::open(host::read_game_addr(world).parse().unwrap()).await;
    let proxy_addr = proxy.addr;
    world.gm_proxy = Some(proxy);
    host::claim_rowan(world, &pack).await;
    world.ai_gm = Some(start_ai_gm_at(proxy_addr, world.model.clone()).await);
    world.pack = Some(pack);
}

#[when(expr = "the AI GM's connection drops")]
async fn the_ai_gms_connection_drops(world: &mut World) {
    find_gm_proxy(world).drop_connections().await;
}

/// The AI GM's connection closes, and the proxy keeps the connection it opens next waiting.
#[when(expr = "the AI GM's connection drops while the proxy holds new connections")]
async fn the_ai_gms_connection_drops_and_new_ones_wait(world: &mut World) {
    let proxy = find_gm_proxy(world);
    proxy.hold_new_connections();
    proxy.drop_connections().await;
}

#[when(expr = "the proxy lets the AI GM connect again")]
fn the_proxy_lets_the_ai_gm_connect_again(world: &mut World) {
    find_gm_proxy(world).release_new_connections();
}

fn find_gm_proxy(world: &World) -> &DroppingProxy {
    world
        .gm_proxy
        .as_ref()
        .unwrap_or_else(|| panic!("no proxy in front of the AI GM"))
}

#[given(expr = "a scripted model that says {string} to the session")]
fn a_scripted_model_that_says_to_the_session(world: &mut World, text: String) {
    let args = serde_json::json!({ "to": "session", "text": text });
    world.model.push(&[("say", &args.to_string())]);
}

#[given(expr = "a scripted model whose first call fails in transport")]
fn a_scripted_model_whose_first_call_fails_in_transport(world: &mut World) {
    world.model.push_error(CompletionError::Transport(
        "model transport error".to_string(),
    ));
}

#[given(expr = "a scripted model that says the roll lands once the round has run")]
fn a_scripted_model_that_says_the_roll_lands(world: &mut World) {
    world
        .model
        .push(&[("say", r#"{"to":"session","text":"the roll lands"}"#)]);
}

#[then(expr = "the model's observation says older missed messages were dropped")]
async fn the_models_observation_says_older_messages_were_dropped(world: &mut World) {
    let label = "an observation that says messages were dropped";
    find_ai_gm(world)
        .advance_until(label, async || {
            let observations = list_turn_observations(world);
            let says_dropped = observations
                .iter()
                .any(|observation| observation["is_missed_truncated"] == true);
            says_dropped
                .then_some(())
                .ok_or_else(|| format!("{observations:?}"))
        })
        .await;
}

#[when(expr = "the player says hello")]
async fn the_player_says_hello(world: &mut World) {
    let (offset, _) = host::send_player_line(world, "say hello", "\"kind\":\"say\"").await;
    advance_until_player_text(world, offset, "evening").await;
}

#[when(expr = "the player says {string} and the model is called")]
async fn the_player_says_and_the_model_is_called(world: &mut World, text: String) {
    host::send_player_line(world, &format!("say {text}"), "\"kind\":\"say\"").await;
    wait_model_call(&world.model, find_ai_gm(world)).await;
}

#[when(expr = "the player travels to Docks Street")]
async fn the_player_travels_to_docks_street(world: &mut World) {
    let (offset, _) =
        host::send_player_line(world, "travel docks_street", "\"kind\":\"queued\"").await;
    host::run_heartbeat(world).await;
    world.round_ticks = host::wait_rounds_to_view(world, offset).await;
}

#[when(expr = "the player tries exert")]
async fn the_player_tries_exert(world: &mut World) {
    let (offset, _) = host::send_player_line(world, "exert", "\"kind\":\"queued\"").await;
    host::run_heartbeat(world).await;
    world.round_ticks = host::wait_rounds_to_view(world, offset).await;
    advance_until_player_text(world, offset, "the roll lands").await;
}

#[then(expr = "world time moved one round")]
fn world_time_moved_one_round(world: &mut World) {
    let world_time_ticks = replay_world(host::find_pack(world)).world_time;
    assert_eq!(
        world_time_ticks,
        world.world_time_before_ticks + 1,
        "the turn played another round"
    );
}

#[then(expr = "one round ran")]
#[then(expr = "the queued line ran in one round")]
fn one_round_ran(world: &mut World) {
    assert_eq!(
        world.round_ticks,
        [world.world_time_before_ticks + 1],
        "more than one round ran"
    );
}

#[then(expr = "the model narrated the rolls in a turn the round started")]
fn the_model_narrated_the_rolls(world: &mut World) {
    let observations = list_turn_observations(world);
    let last = observations.last().expect("a turn");
    assert_eq!(last["cause"], "round", "{last}");
    let round = read_newest_round(last);
    assert_eq!(round["is_new"], true, "{last}");
    let rolls = round["rolls"].as_array();
    assert!(rolls.is_some_and(|rolls| !rolls.is_empty()), "{last}");
}

#[when(expr = "a player queues travel while the model answers their say")]
async fn a_player_queues_travel_while_the_model_answers_their_say(world: &mut World) {
    let pack = copy_pack("docks", "host-close-turns");
    host::serve_in_process(world, &pack).await;
    let model = ScriptedModel::default();
    model.hold_next();
    let gm = start_ai_gm(world, model.clone()).await;
    host::claim_rowan(world, &pack).await;
    world.world_time_before_ticks = replay_world(&pack).world_time;
    host::send_player_line(world, "say hello", "\"kind\":\"say\"").await;
    wait_model_call(&model, &gm).await;
    let (offset, _) =
        host::send_player_line(world, "travel docks_street", "\"kind\":\"queued\"").await;
    host::run_heartbeat(world).await;
    gm.advance(HOLD).await;
    world.round_ticks = host::wait_rounds_to_view(world, offset).await;
    stop_ai_gm(world, gm);
    world.pack = Some(pack);
}

/// Waits for the first call to `model`, which `gm` runs on.
async fn wait_model_call(model: &ScriptedModel, gm: &AiGm) {
    gm.advance_until("a model call", async || match model.calls().len() {
        0 => Err("no call"),
        _ => Ok(()),
    })
    .await;
}

fn bind_free_listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|err| panic!("bind: {err}"));
    listener
        .set_nonblocking(true)
        .unwrap_or_else(|err| panic!("nonblocking: {err}"));
    let addr = listener
        .local_addr()
        .unwrap_or_else(|err| panic!("local_addr: {err}"))
        .to_string();
    (listener, addr)
}

fn has_accepted_any(listeners: &[TcpListener]) -> bool {
    for listener in listeners {
        match listener.accept() {
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
            Ok(_) => return true,
            Err(err) => panic!("accept: {err}"),
        }
    }
    false
}

const STUB_SAY: &[(&str, &str)] = &[("say", r#"{"to":"session","text":"STUB-SAY-FIXTURE"}"#)];

#[when(expr = "a hung model call meets a queued player line")]
async fn a_hung_model_call_meets_a_queued_player_line(world: &mut World) {
    let (gm, pack, stub_log) =
        start_http_turn(world, "host-hang", [Reply::Hang, Reply::Hang]).await;
    host::run_heartbeat(world).await;
    gm.advance(MODEL_CALL_TIMEOUT).await;
    wait_stub(&stub_log, 1, 1).await;
    assert_eq!(
        stub_log.lock().unwrap().posts.len(),
        1,
        "retried before the delay"
    );
    gm.advance(RETRY_BACKOFF).await;
    wait_stub(&stub_log, 2, 1).await;
    gm.advance(MODEL_CALL_TIMEOUT).await;
    wait_stub(&stub_log, 2, 2).await;
    world.round_ticks = host::wait_rounds_to_view(world, world.player_text_offset).await;
    world.ai_gm = Some(gm);
    world.pack = Some(pack);
}

#[when(expr = "a model answers 500 once and then speaks")]
async fn a_model_answers_500_once_and_then_speaks(world: &mut World) {
    let replies = [
        Reply::Status(500, "{\"error\":\"busy\"}"),
        Reply::Tools(STUB_SAY),
        Reply::Tools(&[]),
    ];
    let (gm, pack, stub_log) = start_http_turn(world, "host-retry", replies).await;
    wait_stub(&stub_log, 1, 1).await;
    gm.advance(RETRY_BACKOFF).await;
    wait_stub(&stub_log, 3, 3).await;
    end_http_turn(world, gm, pack, stub_log).await;
}

#[when(expr = "a model answers 401")]
async fn a_model_answers_401(world: &mut World) {
    let replies = [Reply::Status(401, UNAUTHORIZED_BODY)];
    let (gm, pack, stub_log) = start_http_turn(world, "host-unauthorized", replies).await;
    wait::text_after(&gm.err, 0, "model call returned 401").await;
    end_http_turn(world, gm, pack, stub_log).await;
}

#[when(expr = "a model answers with a redirect")]
async fn a_model_answers_with_a_redirect(world: &mut World) {
    let replies = [Reply::RedirectSameOrigin, Reply::Status(200, "")];
    let (gm, pack, stub_log) = start_http_turn(world, "host-redirect", replies).await;
    world.model_stub_log = Some(Arc::clone(&stub_log));
    wait::text_after(&gm.err, 0, "model call returned 307").await;
    end_http_turn(world, gm, pack, stub_log).await;
}

#[then(expr = "the error line reads {string}")]
fn the_error_line_reads(world: &mut World, text: String) {
    let err = &world.stderr;
    assert!(err.lines().any(|line| line == text), "{err}");
}

#[then(expr = "the redirect's path got no request")]
fn the_redirects_path_got_no_request(world: &mut World) {
    let stub_log = world.model_stub_log.as_ref().expect("a model stub");
    let posts = &stub_log.lock().unwrap().posts;
    assert!(
        posts
            .iter()
            .all(|post| post.starts_with("POST /chat/completions ")),
        "{posts:?}"
    );
}

/// A provider 401 body that echoes the key back, the way some providers do.
const UNAUTHORIZED_BODY: &str =
    "{\"error\":{\"message\":\"Incorrect API key provided: test-key\",\n \"code\":\"invalid_api_key\"}}";

#[then(expr = "the error line shows the provider's text without the key")]
fn the_error_line_shows_the_providers_text_without_the_key(world: &mut World) {
    let err = &world.stderr;
    let line = err
        .lines()
        .find(|line| line.starts_with("model call returned 401: "))
        .unwrap_or_else(|| panic!("no 401 line\n{err}"));
    assert!(line.contains("Incorrect API key provided"), "{line}");
    assert!(line.contains("invalid_api_key"), "{line}");
    assert!(!err.contains("test-key"), "{err}");
}

#[then(expr = "the model's say landed")]
fn the_models_say_landed(world: &mut World) {
    let tape = speech::read_tape_text(world);
    assert!(tape.contains("STUB-SAY-FIXTURE"), "{tape}");
}

#[then(expr = "the model's say did not land")]
fn the_models_say_did_not_land(world: &mut World) {
    let tape = speech::read_tape_text(world);
    assert!(!tape.contains("STUB-SAY-FIXTURE"), "{tape}");
}

/// Starts an AI GM on `HttpModel` against a stub that answers with `replies`, for a pack copy whose
/// player has queued travel and then says hello. Returns the AI GM, the pack and the stub's log once
/// the turn the speech started has sent its first request.
async fn start_http_turn(
    world: &mut World,
    label: &str,
    replies: impl IntoIterator<Item = Reply, IntoIter: Send + 'static>,
) -> (AiGm, PathBuf, Arc<Mutex<StubLog>>) {
    let pack = queue_travel(world, label).await;
    let (stub_port, stub_log) = start_model_stub(replies);
    let gm = start_ai_gm(world, build_http_model(stub_port)).await;
    host::send_player_line(world, "say hello", "\"kind\":\"say\"").await;
    gm.advance_until("a request to the model stub", async || {
        match stub_log.lock().unwrap().posts.len() {
            0 => Err("no request"),
            _ => Ok(()),
        }
    })
    .await;
    (gm, pack, stub_log)
}

/// Runs the queued travel's round, stops the AI GM, checks each post the stub read, and
/// keeps the AI GM's error text and the pack.
async fn end_http_turn(world: &mut World, gm: AiGm, pack: PathBuf, stub_log: Arc<Mutex<StubLog>>) {
    host::run_heartbeat(world).await;
    world.round_ticks = host::wait_rounds_to_view(world, world.player_text_offset).await;
    world.stderr = support::read_text(&gm.err);
    stop_ai_gm(world, gm);
    for post in &stub_log.lock().unwrap().posts {
        assert_chat_post(post);
    }
    world.pack = Some(pack);
}

/// A pack copy, served in this process, with Rowan claimed and travel queued for the next
/// heartbeat.
async fn queue_travel(world: &mut World, label: &str) -> PathBuf {
    let pack = copy_pack("docks", label);
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.world_time_before_ticks = replay_world(&pack).world_time;
    world.player_text_offset =
        host::send_player_line(world, "travel docks_street", "\"kind\":\"queued\"")
            .await
            .0;
    pack
}

fn build_http_model(port: u16) -> HttpModel {
    HttpModel::new(Settings::new(
        "test-key",
        format!("http://127.0.0.1:{port}"),
        "grok-test",
    ))
    .unwrap_or_else(|err| panic!("{err}"))
}

/// One answer from the model stub.
#[derive(Clone, Copy)]
pub(crate) enum Reply {
    /// Read the request and never answer.
    Hang,
    /// Answer with this HTTP status and body.
    Status(u16, &'static str),
    /// Answer 307 with a `Location` on another port's `/v1/traces`.
    RedirectCrossOrigin(u16),
    /// Answer 307 with a `Location` on this stub's own `/redirected`.
    RedirectSameOrigin,
    /// Answer 200 with these tool calls, each a name and its arguments.
    Tools(&'static [(&'static str, &'static str)]),
}

/// A chat-completions endpoint on a free port. Each connection gets the next reply, then
/// the stub waits for the client to close it. When the replies run out it stops listening.
pub(crate) fn start_model_stub(
    replies: impl IntoIterator<Item = Reply, IntoIter: Send + 'static>,
) -> (u16, Arc<Mutex<StubLog>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|err| panic!("bind: {err}"));
    let port = listener
        .local_addr()
        .unwrap_or_else(|err| panic!("local_addr: {err}"))
        .port();
    let stub_log = Arc::new(Mutex::new(StubLog::default()));
    let thread_stub_log = Arc::clone(&stub_log);
    let mut replies = replies.into_iter();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (Ok(mut stream), Some(reply)) = (stream, replies.next()) else {
                break;
            };
            thread_stub_log
                .lock()
                .unwrap()
                .posts
                .push(read_http(&mut stream));
            let answer = match reply {
                Reply::Hang => None,
                Reply::Status(status, body) => Some((status, String::new(), body.to_string())),
                Reply::RedirectCrossOrigin(port) => Some((
                    307,
                    format!("Location: http://127.0.0.1:{port}/v1/traces\r\n"),
                    String::new(),
                )),
                Reply::RedirectSameOrigin => Some((
                    307,
                    format!("Location: http://127.0.0.1:{port}/redirected\r\n"),
                    String::new(),
                )),
                Reply::Tools(calls) => Some((200, String::new(), render_completion(calls))),
            };
            if let Some((status, extra_header, body)) = answer {
                let reason = if status == 200 { "OK" } else { "Error" };
                let header = format!(
                    "HTTP/1.1 {status} {reason}\r\n{extra_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body.as_bytes());
                let _ = stream.shutdown(Shutdown::Write);
            }
            let _ = stream.set_read_timeout(None);
            let mut buf = [0u8; 8];
            while matches!(stream.read(&mut buf), Ok(read) if read > 0) {}
            thread_stub_log.lock().unwrap().close_count += 1;
        }
    });
    (port, stub_log)
}

/// Waits until the stub has read `posts` requests and seen `close_count` of their connections close.
async fn wait_stub(stub_log: &Mutex<StubLog>, posts: usize, close_count: usize) {
    wait::until(
        &format!("{posts} posts and {close_count} closes"),
        async || {
            let stub_log = stub_log.lock().unwrap();
            if stub_log.posts.len() >= posts && stub_log.close_count >= close_count {
                Ok(())
            } else {
                Err(format!(
                    "{} posts and {} closes",
                    stub_log.posts.len(),
                    stub_log.close_count
                ))
            }
        },
    )
    .await;
}

/// Sets the model variables but `missing`, and clears `RUST_LOG` and every `OTEL_*` variable
/// the tests run with.
pub(crate) fn apply_model_env(command: &mut Command, missing: Option<&str>) {
    for var in std::env::vars_os().filter_map(|(var, _)| var.into_string().ok()) {
        if var == "RUST_LOG" || var.starts_with("OTEL_") {
            command.env_remove(var);
        }
    }
    for (var, value) in [
        ("SPOOK_GM_KEY", "test-key"),
        ("SPOOK_GM_URL", "http://127.0.0.1:9"),
        ("SPOOK_GM_MODEL", "grok-test"),
    ] {
        if missing == Some(var) {
            command.env_remove(var);
        } else {
            command.env(var, value);
        }
    }
}

fn assert_chat_post(raw: &str) {
    let head = raw.split("\r\n\r\n").next().unwrap_or(raw);
    assert!(head.starts_with("POST /chat/completions "), "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("authorization: bearer test-key"),
        "{head}"
    );
}

fn read_http(stream: &mut TcpStream) -> String {
    let _ = stream.set_read_timeout(Some(support::WAIT_LIMIT));
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) | Err(_) => return String::from_utf8_lossy(&buf).into_owned(),
            Ok(_) => {
                buf.push(byte[0]);
                if buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
        }
    }
    let header = String::from_utf8_lossy(&buf);
    let mut length = 0usize;
    for line in header.lines() {
        if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = rest.trim().parse().unwrap_or(0);
        }
    }
    let header_len = buf.len();
    while buf.len() < header_len + length {
        match stream.read(&mut byte) {
            Ok(0) | Err(_) => break,
            Ok(_) => buf.push(byte[0]),
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}
