//! One real round against a live chat-completions provider.
//!
//! Ignored by default. It needs `SPOOK_GM_KEY`, `SPOOK_GM_URL`, and
//! `SPOOK_GM_MODEL`, the same three settings `spook ai-gm` reads:
//!
//! ```sh
//! SPOOK_GM_KEY=ollama SPOOK_GM_URL=http://localhost:11434/v1 SPOOK_GM_MODEL=qwen2.5:0.5b \
//!   cargo test -p spook --test integration live_round:: --locked -- --ignored --nocapture
//! ```
//!
//! The test hosts a copy of the docks pack with `spook run`, connects `spook ai-gm`,
//! and queues one player verb. A small pass-through proxy sits between
//! `ai-gm` and the provider so the test can see each model call and its HTTP
//! status. The round passes when every model call returned 2xx, `ai-gm`
//! printed no model-call failure, stayed up, and the queued verb committed one
//! round. What the model says does not matter.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::support::{
    build_pack_arg, copy_pack, create_fresh_dir, drain, read_text, Process, WAIT_LIMIT,
};

/// Long enough for one call, one retry, and a slow CPU-only model.
const ROUND_BOUND: Duration = Duration::from_secs(240);

struct Call {
    status: u16,
    body: String,
}

#[test]
#[ignore = "needs a live provider: set SPOOK_GM_KEY, SPOOK_GM_URL, SPOOK_GM_MODEL"]
fn a_live_model_commits_one_round() {
    let key = read_env_var("SPOOK_GM_KEY");
    let upstream = read_env_var("SPOOK_GM_URL")
        .trim_end_matches('/')
        .to_string();
    let model = read_env_var("SPOOK_GM_MODEL");
    println!("live round: model {model} at {upstream}");

    let pack = copy_pack("docks", "live-round");
    let pack_text = build_pack_arg(&pack);
    let port = find_free_port();
    let addr = format!("127.0.0.1:{port}");

    let mut host = crate::support::spawn(&["--addr", &addr, "run", &pack_text]);
    wait_port(&addr, &mut host);

    let (proxy, calls) = start_proxy(upstream);
    let gm_dir = create_fresh_dir("live-round-ai-gm");
    let mut ai_gm = spawn_ai_gm(&gm_dir, &addr, &key, &format!("http://{proxy}"), &model);
    wait_text(&ai_gm, &ai_gm.stderr, "listening");

    let start_ticks = read_world_time(&pack);
    let mut player = crate::support::spawn(&["--addr", &addr, "play"]);
    let stdin = player.stdin.as_mut().expect("player stdin");
    stdin.write_all(b"rowan\n").expect("pick rowan");
    stdin.flush().expect("flush pick");
    wait_text(&player, &player.stdout, "You are in");
    let stdin = player.stdin.as_mut().expect("player stdin");
    stdin
        .write_all(b"travel docks_street\n")
        .expect("send travel");
    stdin.flush().expect("flush travel");

    let advanced = wait_advance(&pack, start_ticks, &mut ai_gm);
    let ai_gm_stderr = read_text(&ai_gm.stderr);
    let up = ai_gm.child.try_wait().ok().flatten().is_none();
    let recorded: Vec<(u16, String)> = calls
        .lock()
        .unwrap()
        .iter()
        .map(|call| (call.status, call.body.clone()))
        .collect();

    for (index, (status, body)) in recorded.iter().enumerate() {
        let acted = body.contains("\"tool_calls\"");
        println!(
            "model call {}: HTTP {status}, tool call: {acted}, reply: {}",
            index + 1,
            shorten(body)
        );
    }

    drop(player);
    drop(ai_gm);
    drop(host);
    let _ = fs::remove_dir_all(&pack);
    let logs = fs::read_dir(gm_dir.join("logs"));
    for log in logs.into_iter().flatten().flatten() {
        println!("{}", fs::read_to_string(log.path()).unwrap_or_default());
    }

    assert!(
        !recorded.is_empty(),
        "ai-gm never called the model\n{ai_gm_stderr}"
    );
    for (status, body) in &recorded {
        assert!(
            (200..300).contains(status),
            "model call returned {status}: {}",
            shorten(body)
        );
    }
    let failures: Vec<&str> = ai_gm_stderr
        .lines()
        .filter(|line| line.starts_with("model call"))
        .collect();
    assert!(failures.is_empty(), "ai-gm reported {failures:?}");
    assert!(up, "ai-gm exited\n{ai_gm_stderr}");
    assert!(
        advanced,
        "the queued verb did not commit a round\n{ai_gm_stderr}"
    );
    println!(
        "live round passed: {} model call(s), one round committed",
        recorded.len()
    );
}

fn read_env_var(var: &str) -> String {
    match std::env::var(var) {
        Ok(value) if !value.is_empty() => value,
        _ => panic!("{var} is unset; this test needs a live provider"),
    }
}

fn spawn_ai_gm(dir: &Path, addr: &str, key: &str, url: &str, model: &str) -> Process {
    let args = ["--addr", addr, "ai-gm"];
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_spook"));
    command
        .args(args)
        .current_dir(dir)
        .env("SPOOK_GM_KEY", key)
        .env("SPOOK_GM_URL", url)
        .env("SPOOK_GM_MODEL", model)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = command
        .spawn()
        .unwrap_or_else(|err| panic!("spawn ai-gm: {err}"));
    let stdout = Arc::new(Mutex::new(String::new()));
    let stderr = Arc::new(Mutex::new(String::new()));
    let drains = vec![
        drain(child.stdout.take().unwrap(), Arc::clone(&stdout)),
        drain(child.stderr.take().unwrap(), Arc::clone(&stderr)),
    ];
    Process {
        command_line: format!("spook {}", args.join(" ")),
        child,
        stdin: None,
        stdout,
        stderr,
        drains,
    }
}

/// Forward each POST to `{upstream}/chat/completions` and record the status
/// and reply body. Request headers are never logged, so the key stays out of
/// the output. The proxy follows no redirect, so the key it forwards reaches
/// only that upstream.
fn start_proxy(upstream: String) -> (String, Arc<Mutex<Vec<Call>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|err| panic!("bind: {err}"));
    let addr = listener.local_addr().unwrap().to_string();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let slot = Arc::clone(&calls);
    thread::spawn(move || {
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(180))
            .build()
            .unwrap_or_else(|err| panic!("client: {err}"));
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                break;
            };
            let (auth, body) = read_request(&mut stream);
            let mut request = client
                .post(format!("{upstream}/chat/completions"))
                .header("Content-Type", "application/json")
                .body(body);
            if let Some(auth) = auth {
                request = request.header("Authorization", auth);
            }
            let (status, reply) = match request.send() {
                Ok(response) => {
                    let status = response.status().as_u16();
                    (status, response.text().unwrap_or_default())
                }
                Err(err) => (502, format!("{{\"proxy\":\"{err}\"}}")),
            };
            slot.lock().unwrap().push(Call {
                status,
                body: reply.clone(),
            });
            let header = format!(
                "HTTP/1.1 {status} Proxied\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                reply.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (addr, calls)
}

fn read_request(stream: &mut TcpStream) -> (Option<String>, Vec<u8>) {
    let _ = stream.set_read_timeout(Some(WAIT_LIMIT));
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(0) | Err(_) => return (None, Vec::new()),
            Ok(_) => buf.push(byte[0]),
        }
    }
    let head = String::from_utf8_lossy(&buf).into_owned();
    let mut length = 0usize;
    let mut auth = None;
    for line in head.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("content-length:") {
            length = rest.trim().parse().unwrap_or(0);
        }
        if lower.starts_with("authorization:") {
            auth = Some(line["authorization:".len()..].trim().to_string());
        }
    }
    let mut body = vec![0u8; length];
    let _ = stream.read_exact(&mut body);
    (auth, body)
}

fn find_free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap_or_else(|err| panic!("bind: {err}"))
        .local_addr()
        .unwrap()
        .port()
}

fn wait_port(addr: &str, host: &mut Process) {
    let start = Instant::now();
    while TcpStream::connect(addr).is_err() {
        if let Some(status) = host.child.try_wait().unwrap() {
            panic!("spook run exited {status:?}\n{}", read_text(&host.stderr));
        }
        if start.elapsed() > WAIT_LIMIT {
            panic!("spook run did not listen");
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn wait_text(proc: &Process, slot: &Arc<Mutex<String>>, needle: &str) {
    let start = Instant::now();
    while !read_text(slot).contains(needle) {
        if start.elapsed() > WAIT_LIMIT {
            panic!(
                "missing {needle:?}\nstdout:\n{}\nstderr:\n{}",
                read_text(&proc.stdout),
                read_text(&proc.stderr)
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn read_world_time(pack: &Path) -> u64 {
    let report = spookery_engine::testing::replay_pack(pack).expect("replay");
    let text = std::str::from_utf8(&report.replayed_yaml).expect("save text");
    spookery_engine::parse_save(text)
        .expect("parse the replayed save")
        .world_time
}

fn wait_advance(pack: &Path, start_ticks: u64, host: &mut Process) -> bool {
    let start = Instant::now();
    while start.elapsed() < ROUND_BOUND {
        if let Ok(report) = spookery_engine::testing::replay_pack(pack) {
            if let Ok(text) = std::str::from_utf8(&report.replayed_yaml) {
                if let Ok(replayed_save) = spookery_engine::parse_save(text) {
                    if replayed_save.world_time > start_ticks {
                        return true;
                    }
                }
            }
        }
        if host.child.try_wait().ok().flatten().is_some() {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    false
}

fn shorten(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 300 {
        return line;
    }
    let mut cut: String = line.chars().take(300).collect();
    cut.push_str("...");
    cut
}
