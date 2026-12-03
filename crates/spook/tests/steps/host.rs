use std::fs;
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::mcp_client::{build_event_line, GmClient};
use cucumber::{given, then, when};
use serde_json::{json, Value};
use spookery::protocol::{self, ClientMessage};
use spookery_engine::testing::journal::list_round_keys;
use spookery_engine::testing::{read_position_text, replay_world};
use spookery_engine::{component, ecs, entity, Save};
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use crate::support;
use crate::World;

/// One WebSocket connection to the game port's `/player` or `/gm`. A reader thread
/// appends each message the host sends to `text`, one line each.
pub struct Seat {
    write: Mutex<WebSocket<TcpStream>>,
    /// A seat that stops reading keeps its reading socket here, unread.
    quiet: Option<WebSocket<TcpStream>>,
    pub text: Arc<Mutex<String>>,
    /// Set once the host closed the connection.
    pub closed: Arc<AtomicBool>,
    next_id: AtomicU64,
}

/// Hangs up, so the reader ends and the host sees the connection close.
impl Drop for Seat {
    fn drop(&mut self) {
        let write = self.write.lock().unwrap_or_else(|err| err.into_inner());
        let _ = write.get_ref().shutdown(std::net::Shutdown::Both);
    }
}

impl Seat {
    /// Dials `/seat` on the game port and starts the reader. The hello is the first line.
    pub async fn open(port: u16, seat: &str) -> Self {
        let seat = seat.to_string();
        support::run_blocking(move || {
            let stream = TcpStream::connect(("127.0.0.1", port))
                .unwrap_or_else(|err| panic!("connect {port}: {err}"));
            Self::from_stream(stream, port, &seat, true)
        })
        .await
    }

    /// Opens `/seat` over a connected `stream`. Without `reading`, nothing reads what the
    /// host sends.
    pub fn from_stream(stream: TcpStream, port: u16, seat: &str, reading: bool) -> Self {
        stream
            .set_nodelay(true)
            .unwrap_or_else(|err| panic!("nodelay: {err}"));
        let write = stream
            .try_clone()
            .unwrap_or_else(|err| panic!("clone: {err}"));
        let url = format!("ws://127.0.0.1:{port}/{seat}");
        let (mut read, _) =
            tungstenite::client(url, stream).unwrap_or_else(|err| panic!("{seat} seat: {err}"));
        let text = Arc::new(Mutex::new(String::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let (slot, ended) = (Arc::clone(&text), Arc::clone(&closed));
        let write = Mutex::new(WebSocket::from_raw_socket(write, Role::Client, None));
        if !reading {
            return Self {
                write,
                quiet: Some(read),
                text,
                closed,
                next_id: AtomicU64::new(1),
            };
        }
        std::thread::spawn(move || {
            loop {
                match read.read() {
                    Ok(Message::Text(line)) => push_line(&slot, &line),
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            ended.store(true, Ordering::SeqCst);
        });
        Self {
            write,
            quiet: None,
            text,
            closed,
            next_id: AtomicU64::new(1),
        }
    }

    /// Sends `command` with `args` under the next id, and returns that id.
    pub fn send(&self, command: &str, args: Value) -> String {
        let id = format!("t{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let message = ClientMessage::new(&id, command, args);
        let text = serde_json::to_string(&message).unwrap_or_else(|err| panic!("{command}: {err}"));
        self.send_raw(Message::text(text));
        id
    }

    /// Sends one WebSocket message as it is.
    pub fn send_raw(&self, message: Message) {
        self.try_send_raw(message)
            .unwrap_or_else(|err| panic!("send: {err}"));
    }

    /// Sends one WebSocket message as it is, or the error a closed connection gives.
    pub fn try_send_raw(&self, message: Message) -> tungstenite::Result<()> {
        let mut write = self.write.lock().unwrap_or_else(|err| err.into_inner());
        write.send(message)
    }

    /// Waits until the host has closed this connection.
    pub async fn wait_closed(&self) {
        poll_until("the host to close the connection", async || {
            self.closed
                .load(Ordering::SeqCst)
                .then_some(())
                .ok_or("still open")
        })
        .await;
    }

    pub fn mark(&self) -> usize {
        support::read_text(&self.text).len()
    }

    /// Waits for the reply to the message `id` named, and returns its line.
    pub async fn wait_reply(&self, id: &str) -> String {
        let tag = format!("\"reply_to\":\"{id}\"");
        poll_until(&format!("the reply to {id}"), async || {
            let text = support::read_text(&self.text);
            text.lines()
                .find(|line| line.contains(&tag))
                .map(str::to_string)
                .ok_or(text)
        })
        .await
    }
}

/// The command a typed line names and its arguments, as `spook play` sends it: `say <text>`
/// speaks to everyone present (`"to": "session"`), and any other first word is a verb with the
/// rest as its target.
pub(crate) fn parse_command(line: &str) -> (&str, Value) {
    match line.split_once(' ') {
        Some(("say", text)) => ("say", json!({ "to": "session", "text": text })),
        Some((command, target)) => (command, json!({ "target": target })),
        None => (line, json!({})),
    }
}

pub struct PlayerClient {
    pub actor_id: String,
    pub seat: Seat,
}

impl PlayerClient {
    pub fn text(&self) -> &Arc<Mutex<String>> {
        &self.seat.text
    }
}

pub struct Host {
    pub game_port: u16,
    pub players: Vec<PlayerClient>,
    pub(crate) gm: Option<GmClient>,
    /// A GM seated on `/gm` on the game port.
    pub ws_gm: Option<Seat>,
    /// A player connection a step opened and did not claim with.
    pub unclaimed: Option<Seat>,
    /// The GM client that called `release` and has not been dropped.
    pub(crate) closed_gm: Option<GmClient>,
    /// Set when `read_presence` opened a GM only to read seats.
    pub gm_probe: bool,
    pub mcp_port: u16,
    pub gm_text: Arc<Mutex<String>>,
    pub opened_save: Vec<u8>,
    pub seated_save: Vec<u8>,
    pub seated_rev: u64,
    pub(crate) process: Option<support::Process>,
    /// A host `serve` runs in this process. Dropped last, so seats close first.
    pub in_process: Option<InProcess>,
}

/// Sent from a step to a thread whose runtime's clock is paused: how far to move it, and the
/// reply once it has moved.
pub(crate) type Advance = (Duration, tokio::sync::oneshot::Sender<()>);

/// `serve` on its own thread, on a current-thread runtime whose clock starts
/// paused. The host's blocking task keeps tokio from auto-advancing, so
/// paused time moves only on `advance`.
pub struct InProcess {
    pub stdout: Arc<Mutex<String>>,
    pub stderr: Arc<Mutex<String>>,
    advance: tokio::sync::mpsc::UnboundedSender<Advance>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for InProcess {
    /// Resolve the shutdown future and wait, so the pack lock is free after.
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Opens the pack the way `spook run` does and serves it in this process.
pub(crate) async fn serve_in_process(world: &mut World, pack: &Path) {
    drop(world.live.take());
    let opened = support::resume(pack);
    let (out, out_pipe) = std::io::pipe().unwrap_or_else(|err| panic!("pipe: {err}"));
    let stderr = Arc::new(Mutex::new(String::new()));
    let loopback: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let mut config = spookery_host::Config::new(loopback);
    config.mcp_addr = Some(loopback);
    config.out = Box::new(out_pipe);
    let (advance, mut advances) = tokio::sync::mpsc::unbounded_channel::<Advance>();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let failed = Arc::clone(&stderr);
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap_or_else(|err| panic!("runtime: {err}"));
        runtime.block_on(async move {
            tokio::spawn(async move {
                while let Some((by, ack)) = advances.recv().await {
                    tokio::time::advance(by).await;
                    let _ = ack.send(());
                }
            });
            let shutdown = async {
                let _ = stopped.await;
            };
            if let Err(err) = spookery_host::serve(opened, config, shutdown).await {
                failed.lock().unwrap().push_str(&format!("serve: {err}\n"));
            }
        });
    });
    let (out, report) = read_addrs(out).await;
    let (game, mcp_addr, seen) = match report {
        Ok(report) => report,
        Err(got) => {
            let _ = thread.join();
            let stderr = support::read_text(&stderr);
            panic!("serve ended before it reported its ports\nstdout:\n{got}\nstderr:\n{stderr}");
        }
    };
    let stdout = Arc::new(Mutex::new(seen));
    drop(support::drain(out, Arc::clone(&stdout)));
    attach(world, pack, game, mcp_addr).in_process = Some(InProcess {
        stdout,
        stderr,
        advance,
        stop: Some(stop),
        thread: Some(thread),
    });
}

/// Moves the in-process host's paused clock forward. Timers due by then have
/// fired when this returns; what they sent the host is queued, so the next
/// `read_presence` is the barrier before reading the save or journal.
pub(crate) async fn advance(world: &World, by: Duration) {
    let host = find_live(world)
        .in_process
        .as_ref()
        .unwrap_or_else(|| panic!("the host is not in this process"));
    let ended = || panic!("the host ended\n{}", support::read_text(&host.stderr));
    let (ack, acked) = tokio::sync::oneshot::channel();
    host.advance.send((by, ack)).unwrap_or_else(|_| ended());
    support::expect_within_limit("the host's clock advance", acked)
        .await
        .unwrap_or_else(|_| ended());
}

pub(crate) fn find_live_mut(world: &mut World) -> &mut Host {
    world
        .live
        .as_mut()
        .unwrap_or_else(|| panic!("no host is listening"))
}

pub(crate) fn find_live(world: &World) -> &Host {
    world
        .live
        .as_ref()
        .unwrap_or_else(|| panic!("no host is listening"))
}

pub(crate) fn read_files(root: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries =
            fs::read_dir(&dir).unwrap_or_else(|err| panic!("read {}: {err}", dir.display()));
        for entry in entries {
            let entry = entry.unwrap_or_else(|err| panic!("dirent {}: {err}", dir.display()));
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .file_name()
                .is_none_or(|n| n != ".pack.lock" && n != ".pack.rw.lock")
            {
                let bytes =
                    fs::read(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                out.push((path, bytes));
            }
        }
    }
    out.sort();
    out
}

pub(crate) fn find_pack(world: &World) -> &Path {
    world
        .pack
        .as_deref()
        .unwrap_or_else(|| panic!("no docks table"))
}

/// Appends `gm_notes: <notes>` to the pack's `pack.yaml` and matches the save to it.
pub(crate) fn append_gm_notes(pack: &Path, notes: &str) {
    let path = pack.join("pack.yaml");
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read pack.yaml: {err}"));
    fs::write(&path, format!("{}\ngm_notes: {notes}\n", text.trim_end())).unwrap();
    spookery_engine::testing::match_save_to_pack(pack);
}

/// The actors whose player `wait` is in that round.
pub(crate) fn list_player_waits(pack: &Path, key: &str) -> Vec<String> {
    let text = spookery_engine::testing::journal::read_record_line(pack, key)
        .unwrap_or_else(|err| panic!("read {key}: {}", err.detail));
    let line: Value =
        serde_json::from_str(text.trim_end()).unwrap_or_else(|err| panic!("{key}: {err}"));
    let rounds = line["rounds"]
        .as_array()
        .unwrap_or_else(|| panic!("rounds"));
    rounds.last().unwrap_or_else(|| panic!("no round"))["intents"]
        .as_array()
        .unwrap_or_else(|| panic!("intents"))
        .iter()
        .filter(|intent| intent["verb"] == "wait" && intent["source"] == "player")
        .map(|intent| {
            intent["actor"]
                .as_str()
                .unwrap_or_else(|| panic!("actor"))
                .to_string()
        })
        .collect()
}

/// Waits until `done` holds for the committed round keys. Each `poll_until`
/// waits for one more round, so a long run only fails when the journal sits
/// still; `want` names the condition in the panic.
pub(crate) async fn wait_rounds_until(
    pack: &Path,
    want: &str,
    done: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let mut seen = 0;
    loop {
        let keys = poll_until(&format!("{want} or a round past {seen}"), async || {
            let keys = list_round_keys(pack);
            if done(&keys) || keys.len() != seen {
                Ok(keys)
            } else {
                Err(seen)
            }
        })
        .await;
        if done(&keys) {
            return keys;
        }
        seen = keys.len();
    }
}

/// Waits until the journal holds at least `count` rounds.
pub(crate) async fn wait_round_count(pack: &Path, count: usize) -> Vec<String> {
    wait_rounds_until(pack, &format!("{count} rounds"), |keys| keys.len() >= count).await
}

/// Waits until a round after `before` holds that actor's player `wait`.
pub(crate) async fn wait_committed_wait(pack: &Path, actor_id: &str, before: usize) -> Vec<String> {
    wait_rounds_until(pack, &format!("{actor_id}'s wait"), |keys| {
        keys.get(before..)
            .unwrap_or_default()
            .iter()
            .any(|key| list_player_waits(pack, key).iter().any(|id| id == actor_id))
    })
    .await
}

pub(crate) struct Pending {
    command_line: String,
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    stderr: Arc<Mutex<String>>,
    stderr_drain: Option<JoinHandle<()>>,
}

pub struct Process {
    pub game: SocketAddr,
    pub mcp_addr: SocketAddr,
    pub(crate) process: support::Process,
}

pub(crate) async fn listen(world: &mut World, pack: &Path) {
    let flags = ["--addr", "127.0.0.1:0"];
    let _ = run_with_flags(world, env!("CARGO_TARGET_TMPDIR").as_ref(), pack, &flags).await;
}

/// Starts `spook run` on `pack` in `dir`, where it writes its `logs/`.
pub(crate) async fn run_with_flags(
    world: &mut World,
    dir: &Path,
    pack: &Path,
    flags: &[&str],
) -> (u16, u16) {
    drop(world.live.take());
    let addrs = wait_addrs(spawn(dir, pack, flags)).await;
    let ports = (addrs.game.port(), addrs.mcp_addr.port());
    attach(world, pack, addrs.game, addrs.mcp_addr).process = Some(addrs.process);
    ports
}

pub(crate) fn read_game_addr(world: &World) -> String {
    format!("127.0.0.1:{}", find_live(world).game_port)
}

pub(crate) fn read_mcp_addr(world: &World) -> String {
    format!("127.0.0.1:{}", find_live(world).mcp_port)
}

/// The listening line `spook run` wrote, as the addresses it bound.
pub(crate) fn parse_addrs(stdout: &str) -> (SocketAddr, SocketAddr) {
    stdout
        .lines()
        .find_map(parse_addrs_line)
        .unwrap_or_else(|| panic!("no listening line\n{stdout}"))
}

/// Starts `spook run` on `pack` in `dir`, where it writes its `logs/`.
pub(crate) fn spawn(dir: &Path, pack: &Path, flags: &[&str]) -> Pending {
    let pack_arg = support::build_pack_arg(pack);
    let args: Vec<&str> = ["run", pack_arg.as_str()]
        .into_iter()
        .chain(flags.iter().copied())
        .collect();
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command.args(&args);
    command
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    let mut child = command
        .spawn()
        .unwrap_or_else(|err| panic!("spawn spook: {err}"));
    let stdin = child.stdin.take();
    let stdout = child
        .stdout
        .take()
        .unwrap_or_else(|| panic!("stdout was not piped"));
    let stderr_pipe = child
        .stderr
        .take()
        .unwrap_or_else(|| panic!("stderr was not piped"));
    let stderr = Arc::new(Mutex::new(String::new()));
    let stderr_drain = support::drain(stderr_pipe, Arc::clone(&stderr));
    Pending {
        command_line: format!("spook {}", args.join(" ")),
        child,
        stdin,
        stdout,
        stderr,
        stderr_drain: Some(stderr_drain),
    }
}

pub(crate) async fn wait_addrs(pending: Pending) -> Process {
    let (pending, game, mcp_addr, seen) = expect_addrs(pending).await;
    let stdout = Arc::new(Mutex::new(seen));
    let stdout_drain = support::drain(pending.stdout, Arc::clone(&stdout));
    Process {
        game,
        mcp_addr,
        process: support::Process {
            command_line: pending.command_line,
            child: pending.child,
            stdin: pending.stdin,
            stdout,
            stderr: pending.stderr,
            drains: pending
                .stderr_drain
                .into_iter()
                .chain([stdout_drain])
                .collect(),
        },
    }
}

fn attach<'a>(
    world: &'a mut World,
    pack: &Path,
    game: SocketAddr,
    mcp_addr: SocketAddr,
) -> &'a mut Host {
    let opened_now = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    drop(world.live.take());
    world.live.insert(Host {
        game_port: game.port(),
        players: Vec::new(),
        gm: None,
        ws_gm: None,
        unclaimed: None,
        closed_gm: None,
        gm_probe: false,
        mcp_port: mcp_addr.port(),
        gm_text: Arc::new(Mutex::new(String::new())),
        opened_save: opened_now.clone(),
        seated_save: opened_now,
        seated_rev: 0,
        process: None,
        in_process: None,
    })
}

/// Reads the pending host's stdout up to its `listening` line, and gives the host back with
/// the two addresses and the text so far. Panics if the host exits first.
async fn expect_addrs(mut pending: Pending) -> (Pending, SocketAddr, SocketAddr, String) {
    let (stdout, report) = read_addrs(pending.stdout).await;
    pending.stdout = stdout;
    match report {
        Ok((game, mcp_addr, seen)) => (pending, game, mcp_addr, seen),
        Err(got) => {
            let status = pending
                .child
                .wait()
                .unwrap_or_else(|err| panic!("wait: {err}"));
            if let Some(drain) = pending.stderr_drain.take() {
                let _ = drain.join();
            }
            panic!(
                "spook run exited {status} before it reported its ports\nstdout:\n{got}\nstderr:\n{}",
                support::read_text(&pending.stderr)
            );
        }
    }
}

/// Reads the host's stdout up to its `listening` line, on a blocking thread, and gives the
/// reader back with the two addresses and the text so far. `Err` is the text before stdout
/// closed without one.
async fn read_addrs<T: Read + Send + 'static>(
    mut stdout: T,
) -> (T, Result<(SocketAddr, SocketAddr, String), String>) {
    support::run_blocking(move || {
        let mut got = Vec::new();
        let mut buf = [0u8; 256];
        let report = loop {
            match stdout.read(&mut buf) {
                Ok(0) => break Err(String::from_utf8_lossy(&got).into_owned()),
                Ok(n) => {
                    got.extend_from_slice(&buf[..n]);
                    if let Some((game, mcp_addr)) = find_addrs(&got) {
                        break Ok((game, mcp_addr, String::from_utf8_lossy(&got).into_owned()));
                    }
                }
                Err(err) => panic!("read stdout: {err}"),
            }
        };
        (stdout, report)
    })
    .await
}

fn find_addrs(buf: &[u8]) -> Option<(SocketAddr, SocketAddr)> {
    let end = buf.iter().rposition(|byte| *byte == b'\n')? + 1;
    let text = std::str::from_utf8(&buf[..end]).unwrap_or_else(|err| panic!("stdout: {err}"));
    text.lines().find_map(parse_addrs_line)
}

fn parse_addrs_line(line: &str) -> Option<(SocketAddr, SocketAddr)> {
    let addrs: protocol::Addrs = serde_json::from_str(line.trim()).ok()?;
    Some((addrs.game.parse().ok()?, addrs.mcp.parse().ok()?))
}

pub(crate) async fn seat_rowan(world: &mut World, pack: &Path) {
    seat_actor(world, pack, "rowan").await;
}

pub(crate) async fn seat_actor(world: &mut World, pack: &Path, actor_id: &str) {
    let port = find_live(world).game_port;
    let seat = connect_actor(port, actor_id).await;
    let seated_now = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    let seated_rev = replay_world(pack).state_rev;
    let live = find_live_mut(world);
    live.players.push(PlayerClient {
        actor_id: actor_id.to_string(),
        seat,
    });
    live.seated_save = seated_now;
    live.seated_rev = seated_rev;
}

pub(crate) async fn seat_gm(world: &mut World) {
    let mcp_addr = read_mcp_addr(world).parse().unwrap();
    let gm = GmClient::connect(mcp_addr)
        .await
        .unwrap_or_else(|err| panic!("seat GM: {err}"));
    find_live_mut(world).gm = Some(gm);
}

/// The first seated player.
fn find_first_player(world: &World) -> &PlayerClient {
    find_live(world)
        .players
        .first()
        .unwrap_or_else(|| panic!("no seated player"))
}

pub(crate) fn read_player_mark(world: &World) -> usize {
    find_first_player(world).seat.mark()
}

pub(crate) fn read_player_text(world: &World) -> String {
    support::read_text(find_first_player(world).text())
}

/// Sends one typed line from the first seated player and waits for its reply. Returns the
/// text mark before the line and the text added through `needle`.
pub(crate) async fn send_player_line(
    world: &mut World,
    line: &str,
    needle: &str,
) -> (usize, String) {
    let actor_id = find_first_player(world).actor_id.clone();
    let mark = read_player_mark(world);
    (mark, send_actor_line(world, &actor_id, line, needle).await)
}

/// Sends one typed line from the first seated player and returns the text mark before it.
pub(crate) fn write_player_line(world: &mut World, line: &str) -> usize {
    let actor_id = find_first_player(world).actor_id.clone();
    write_actor_line(world, &actor_id, line)
}

/// The world times of the rounds the first player hears after `mark`, read once a view
/// follows them. One commit sends all its rounds before any player's view.
pub(crate) async fn wait_rounds_to_view(world: &World, mark: usize) -> Vec<u64> {
    let text = find_first_player(world).text();
    poll_until("a round and the view after it", async || {
        let added = support::read_text(text)
            .get(mark..)
            .unwrap_or_default()
            .to_string();
        let mut rounds = Vec::new();
        for line in added.lines() {
            let Ok(message) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            match message["body"]["kind"].as_str() {
                Some("round") => rounds.extend(message["body"]["world_time"].as_u64()),
                Some("view") if !rounds.is_empty() => return Ok(rounds),
                _ => {}
            }
        }
        Err(added)
    })
    .await
}

pub(crate) async fn wait_player_from(world: &World, mark: usize, needle: &str) -> String {
    wait_suffix(find_first_player(world).text(), mark, needle).await
}

pub(crate) async fn wait_actor_from(
    world: &World,
    actor_id: &str,
    mark: usize,
    needle: &str,
) -> String {
    wait_suffix(find_player_client(world, actor_id).text(), mark, needle).await
}

/// The seated player for `actor_id`.
pub(crate) fn find_player_client<'a>(world: &'a World, actor_id: &str) -> &'a PlayerClient {
    find_live(world)
        .players
        .iter()
        .find(|player| player.actor_id == actor_id)
        .unwrap_or_else(|| panic!("no seat for {actor_id}"))
}

pub(crate) async fn send_gm_tool_call(
    world: &mut World,
    id: u64,
    tool_id: &str,
    arguments: &str,
) -> String {
    let live = find_live_mut(world);
    let gm = live.gm.as_mut().unwrap_or_else(|| panic!("no seated GM"));
    send_tool_call(gm, &live.gm_text, id, tool_id, arguments).await
}

/// A tool call from the GM that called `release` and kept its session.
pub(crate) async fn send_closed_gm_tool_call(
    world: &mut World,
    tool_id: &str,
    arguments: &str,
) -> String {
    let live = find_live_mut(world);
    let gm = live
        .closed_gm
        .as_mut()
        .unwrap_or_else(|| panic!("no closed GM"));
    send_tool_call(gm, &live.gm_text, 92, tool_id, arguments).await
}

/// One tool call. Its events and its result land in the GM text.
async fn send_tool_call(
    gm: &mut GmClient,
    gm_text: &Arc<Mutex<String>>,
    id: u64,
    command: &str,
    arguments: &str,
) -> String {
    let value: Value =
        serde_json::from_str(arguments).unwrap_or_else(|err| panic!("arguments: {err}"));
    let messages = gm
        .call(command, &value)
        .await
        .unwrap_or_else(|err| panic!("gm call: {err}"));
    for event in gm.drain_events() {
        push_line(gm_text, &build_event_line(&event));
    }
    let body = json!(protocol::ToolResult { messages });
    let raw = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "structuredContent": body }
    })
    .to_string();
    push_line(gm_text, &raw);
    raw
}

/// Waits until the GM text contains `needle`, and returns that text.
pub(crate) async fn wait_gm(world: &mut World, needle: &str) -> String {
    poll_until(needle, async || {
        let text = drain_gm_text(world);
        if text.contains(needle) {
            Ok(text)
        } else {
            Err(text)
        }
    })
    .await
}

/// Waits until a seated player or the WebSocket GM hears the round that ends at
/// `world_time`, and returns that line.
pub(crate) async fn wait_round(world: &World, world_time: u64) -> String {
    let tag = format!("\"world_time\":{world_time}}}");
    let live = find_live(world);
    let texts: Vec<&Arc<Mutex<String>>> = live
        .players
        .iter()
        .map(PlayerClient::text)
        .chain(live.ws_gm.as_ref().map(|gm| &gm.text))
        .collect();
    poll_until(
        &format!("the round at world_time {world_time}"),
        async || {
            let mut seen = String::new();
            for text in &texts {
                let text = support::read_text(text);
                if let Some(line) = text
                    .lines()
                    .find(|line| line.contains("\"kind\":\"round\"") && line.contains(&tag))
                {
                    return Ok(line.to_string());
                }
                seen.push_str(&text);
            }
            Err(seen)
        },
    )
    .await
}

/// Calls `check` until it returns `Ok`. After `WAIT_LIMIT` it panics with `want` and
/// the last `Err`, which says what was seen instead, printed as is. Between checks
/// the task sleeps, so other scenarios run.
pub(crate) async fn poll_until<T, Seen: std::fmt::Display>(
    want: &str,
    mut check: impl AsyncFnMut() -> Result<T, Seen>,
) -> T {
    let start = Instant::now();
    loop {
        match check().await {
            Ok(done) => return done,
            Err(seen) if start.elapsed() > support::WAIT_LIMIT => panic!("missing {want}\n{seen}"),
            Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
}

pub(crate) fn read_stdout(world: &World) -> String {
    let live = find_live(world);
    let process = live.process.as_ref().map(|process| &process.stdout);
    let in_process = live
        .in_process
        .as_ref()
        .map(|in_process| &in_process.stdout);
    process
        .or(in_process)
        .map(support::read_text)
        .unwrap_or_default()
}

pub(crate) async fn wait_until(world: &World, want: &str, done: impl Fn(&str) -> bool) -> String {
    poll_until(want, async || {
        let text = read_stdout(world);
        if done(&text) {
            Ok(text)
        } else {
            Err(text)
        }
    })
    .await
}

pub(crate) fn drain_gm_text(world: &mut World) -> String {
    let live = find_live_mut(world);
    if let Some(gm) = live.gm.as_mut() {
        for received in gm.drain() {
            let line = match received {
                Ok(event) => build_event_line(&event),
                Err(err) => err.to_string(),
            };
            push_line(&live.gm_text, &line);
        }
    }
    support::read_text(&live.gm_text)
}

fn push_line(slot: &Arc<Mutex<String>>, line: &str) {
    let mut text = slot.lock().unwrap_or_else(|err| err.into_inner());
    text.push_str(line);
    if !line.ends_with('\n') {
        text.push('\n');
    }
}

pub(crate) fn read_actor_text(world: &World, actor_id: &str) -> String {
    support::read_text(find_player_client(world, actor_id).text())
}

/// Sends one typed line from `actor_id`, waits for its reply, then for `needle` after the
/// mark. Returns the text added since the mark.
pub(crate) async fn send_actor_line(
    world: &mut World,
    actor_id: &str,
    line: &str,
    needle: &str,
) -> String {
    let player = find_player_client(world, actor_id);
    let mark = player.seat.mark();
    let (command, args) = parse_command(line);
    let id = player.seat.send(command, args);
    player.seat.wait_reply(&id).await;
    wait_actor_from(world, actor_id, mark, needle).await
}

/// Sends one typed line from `actor_id` and returns the text mark before it.
pub(crate) fn write_actor_line(world: &mut World, actor_id: &str, line: &str) -> usize {
    let player = find_player_client(world, actor_id);
    let mark = player.seat.mark();
    let (command, args) = parse_command(line);
    player.seat.send(command, args);
    mark
}

pub(crate) fn stop(world: &mut World) {
    let live = find_live_mut(world);
    live.players.clear();
    live.ws_gm.take();
    live.gm.take();
    live.closed_gm.take();
    live.in_process.take();
    if let Some((status, stderr)) = interrupt(world) {
        assert!(status.success(), "host exited {status:?}\n{stderr}");
    }
}

/// Stops the `spook run` child the way a person does, with Ctrl+C (Ctrl+Break on
/// Windows), and returns its exit status and stderr. Seats stay open. `None` when no
/// child host is running.
pub(crate) fn interrupt(world: &mut World) -> Option<(ExitStatus, String)> {
    let mut process = find_live_mut(world).process.take()?;
    send_interrupt(&process.child);
    let status = process
        .child
        .wait()
        .unwrap_or_else(|err| panic!("wait: {err}"));
    Some((status, support::read_text(&process.stderr)))
}

/// Sends SIGINT, which is what Ctrl+C sends.
#[cfg(unix)]
fn send_interrupt(child: &Child) {
    let pid = child.id().to_string();
    let kill = Command::new("kill").args(["-INT", &pid]).status();
    assert!(kill.is_ok_and(|s| s.success()), "kill -INT {pid}");
}

/// Sends Ctrl+Break to the console process group that `spawn` started the child in.
#[cfg(windows)]
fn send_interrupt(child: &Child) {
    const CTRL_BREAK_EVENT: u32 = 1;
    #[link(name = "kernel32")]
    extern "system" {
        fn GenerateConsoleCtrlEvent(ctrl_event: u32, process_group_id: u32) -> i32;
    }
    let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) };
    assert_ne!(sent, 0, "Ctrl+Break: {}", std::io::Error::last_os_error());
}

/// Releases the claim and waits until the host has let go of it.
pub(crate) async fn close_actor(world: &mut World, actor_id: &str) {
    let player = find_player_client(world, actor_id);
    let id = player.seat.send("release", json!({}));
    player.seat.wait_reply(&id).await;
}

/// `close` answers after the seat is free. Dropping the socket does not.
pub(crate) async fn release_gm(world: &mut World) -> String {
    close_gm(world, false).await
}

/// `close`, keeping the session so a later call can be refused.
pub(crate) async fn release_gm_keep_session(world: &mut World) -> String {
    close_gm(world, true).await
}

async fn close_gm(world: &mut World, keep_session: bool) -> String {
    let text = send_gm_tool_call(world, 91, "release", "{}").await;
    assert!(
        text.contains("{\"kind\":\"released\"}"),
        "the host did not confirm the GM claim was released\n{text}"
    );
    let live = find_live_mut(world);
    let gm = live.gm.take();
    if keep_session {
        live.closed_gm = gm;
    }
    live.gm_probe = false;
    text
}

pub(crate) async fn release_probe_gm(world: &mut World) {
    if find_live(world).gm_probe {
        let _ = release_gm(world).await;
    }
}

pub(crate) async fn read_presence(world: &mut World) -> (u32, Vec<String>) {
    let body = call_status(world).await;
    let players = body["presence"]["players"]
        .as_u64()
        .unwrap_or_else(|| panic!("players\n{body}")) as u32;
    let actors = body["presence"]["actors_present"]
        .as_array()
        .unwrap_or_else(|| panic!("actors\n{body}"))
        .iter()
        .map(|id| {
            id.as_str()
                .unwrap_or_else(|| panic!("actor\n{body}"))
                .to_string()
        })
        .collect();
    (players, actors)
}

pub(crate) async fn call_status(world: &mut World) -> Value {
    if find_live(world).gm.is_none() {
        let mcp_addr = read_mcp_addr(world).parse().unwrap();
        let gm = GmClient::connect(mcp_addr)
            .await
            .unwrap_or_else(|err| panic!("status: {err}"));
        let live = find_live_mut(world);
        live.gm = Some(gm);
        live.gm_probe = true;
    }
    call_gm_tool(world, "status", "{}").await
}

/// One GM tool call; the body of its reply.
pub(crate) async fn call_gm_tool(world: &mut World, command: &str, arguments: &str) -> Value {
    read_reply(&send_gm_tool_call(world, 1, command, arguments).await)
}

/// The body of the reply in a tool call's result line: the last message.
pub(crate) fn read_reply(line: &str) -> Value {
    let value: Value =
        serde_json::from_str(line).unwrap_or_else(|err| panic!("result json: {err}\n{line}"));
    let messages = value["result"]["structuredContent"]["messages"].as_array();
    messages
        .and_then(|messages| messages.last())
        .map(|reply| reply["body"].clone())
        .unwrap_or_else(|| panic!("no reply\n{line}"))
}

pub(crate) async fn wait_players(world: &mut World, expected: u32) {
    wait_presence(world, &format!("players {expected}"), |players, _| {
        players == expected
    })
    .await;
}

/// Waits until the GM status presence passes `done`; `want` names it in the panic.
pub(crate) async fn wait_presence(
    world: &mut World,
    want: &str,
    done: impl Fn(u32, &[String]) -> bool,
) {
    poll_until(want, async || {
        let (players, actors) = read_presence(world).await;
        if done(players, &actors) {
            Ok(())
        } else {
            Err(format!("{players} players, actors {actors:?}"))
        }
    })
    .await;
}

/// A new player connection claims `actor`. Returns the claim's reply line.
pub(crate) async fn claim(world: &World, actor: &str) -> String {
    let seat = Seat::open(find_live(world).game_port, "player").await;
    let id = seat.send("claim", json!({ "actor": actor }));
    seat.wait_reply(&id).await
}

/// Opens a player connection, claims `actor_id`, and waits for the first view.
async fn connect_actor(port: u16, actor_id: &str) -> Seat {
    let seat = Seat::open(port, "player").await;
    let id = seat.send("claim", json!({ "actor": actor_id }));
    let reply = seat.wait_reply(&id).await;
    assert!(
        reply.contains("\"kind\":\"claimed\""),
        "{actor_id} was not seated\n{reply}"
    );
    wait_suffix(&seat.text, 0, "\"kind\":\"view\"").await;
    seat
}

pub(crate) async fn wait_suffix(slot: &Arc<Mutex<String>>, mark: usize, needle: &str) -> String {
    poll_until(needle, async || {
        let text = support::read_text(slot);
        let added = text.get(mark..).unwrap_or("").to_string();
        if added.contains(needle) {
            Ok(added)
        } else {
            Err(added)
        }
    })
    .await
}

pub(crate) async fn run(world: &mut World, args: &[&str]) {
    let (status, stdout, stderr) = support::run_spook(args).await;
    world.code = status.code();
    world.stdout = stdout;
    world.stderr = stderr;
}

/// The flags `actor` holds, in id order.
pub(crate) fn read_flags(world: &ecs::World<Save>, actor: &str) -> Vec<String> {
    let actor = entity::Id::Actor(actor.into());
    let flags = world.reader().get::<component::Flag>(&actor);
    flags.iter().map(|(flag, ())| flag.to_string()).collect()
}

/// The id of the cast member or place in `defs` whose name is `text`; any other text, such as
/// an id or an exit address, as written.
pub(crate) fn resolve_id(defs: &spookery_engine::testing::PackDefs, text: &str) -> String {
    let cast = defs.cast.keys().map(spookery_engine::ActorId::as_str);
    let mut ids = cast.chain(defs.places.keys().map(spookery_engine::PlaceId::as_str));
    let named = ids.find(|id| defs.get_name(id) == Some(text));
    named.unwrap_or(text).to_string()
}

#[given(expr = "a docks table with a GM and a seated player")]
async fn a_docks_table_with_a_gm_and_a_seated_player(world: &mut World) {
    let pack = support::copy_pack("docks", "round");
    listen(world, &pack).await;
    seat_gm(world).await;
    seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[when(expr = "the operator runs spook round")]
async fn the_operator_runs_spook_round(world: &mut World) {
    let pack = find_pack(world).to_path_buf();
    run(world, &["round", pack.to_str().unwrap()]).await;
}

#[when(expr = "the operator runs status")]
async fn the_operator_runs_status(world: &mut World) {
    let pack = support::build_pack_arg(find_pack(world));
    run(world, &["status", &pack]).await;
}

#[when(expr = "the operator passes {string} as --addr {word} {word}")]
async fn the_operator_passes_an_address_before_or_after_a_command(
    world: &mut World,
    addr: String,
    placement: String,
    command: String,
) {
    let pack = find_pack(world).to_path_buf();
    let addr_args = ["--addr", addr.as_str()];
    let command_args = [command.as_str()];
    let (leading_args, trailing_args): (&[&str], &[&str]) = match placement.as_str() {
        "after" => (&command_args, &addr_args),
        "before" => (&addr_args, &command_args),
        other => panic!("unknown placement {other}"),
    };
    run(world, &[leading_args, trailing_args].concat()).await;
    if world.code == Some(2) {
        let pack_args = [pack.to_str().unwrap()];
        run(world, &[leading_args, trailing_args, &pack_args].concat()).await;
    }
}

#[when(expr = "the player waits")]
async fn the_player_waits(world: &mut World) {
    let (mark, added) = send_player_line(world, "wait", "\"kind\":").await;
    world.mark = mark;
    world.player_added = added;
}

#[when(expr = "the player travels to {string}")]
async fn the_player_travels_to(world: &mut World, place: String) {
    let (mark, added) = send_player_line(world, &format!("travel {place}"), "\"kind\":").await;
    world.mark = mark;
    world.player_added = added;
}

#[when(expr = "rowan travels via stairs at tick {int}")]
async fn rowan_travels_via_stairs(world: &mut World, tick: u64) {
    assert_eq!(replay_world(find_pack(world)).world_time, tick);
    let (mark, added) = send_player_line(world, "travel stairs", "\"kind\":").await;
    world.mark = mark;
    world.player_added = added;
}

#[when(expr = "the GM commits the round")]
async fn the_gm_commits_the_round(world: &mut World) {
    world.stdout = send_gm_tool_call(world, 2, "commit", r#"{"include_round":true}"#).await;
}

#[then(expr = "the player line is queued")]
fn the_player_line_is_queued(world: &mut World) {
    assert!(
        world.player_added.contains("\"kind\":\"queued\""),
        "{}",
        world.player_added
    );
    assert!(
        !world.player_added.contains("\"kind\":\"attempt_outcome\""),
        "{}",
        world.player_added
    );
    world.mark = read_player_mark(world);
}

#[then(expr = "status exits 0")]
fn status_exits_0(world: &mut World) {
    assert_eq!(
        world.code,
        Some(0),
        "stdout:\n{}\nstderr:\n{}",
        world.stdout,
        world.stderr
    );
}

#[then(expr = "one round was played")]
fn one_round_was_played(world: &mut World) {
    assert_eq!(replay_world(find_pack(world)).round_index, 1);
}

#[then(expr = "no round was played")]
fn no_round_was_played(world: &mut World) {
    assert_eq!(replay_world(find_pack(world)).round_index, 0);
}

#[then(expr = "round index is {int}")]
fn round_index_is(world: &mut World, index: u64) {
    assert_eq!(replay_world(find_pack(world)).round_index, index);
}

#[then(expr = "world_time is 1080")]
fn world_time_is_1080(world: &mut World) {
    assert_eq!(replay_world(find_pack(world)).world_time, 1080);
}

#[then(expr = "world_time is 1085")]
async fn world_time_is_1085(world: &mut World) {
    wait_round(world, 1085).await;
}

#[given(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<place>\S+|"[^"]+")$"#)]
#[then(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<place>\S+|"[^"]+")$"#)]
fn is_in(world: &mut World, actor: String, place: String) {
    let pack = find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let [actor_id, place_id] =
        [&actor, &place].map(|text| resolve_id(&defs, text.trim_matches('"')));
    assert_eq!(read_position_text(&now, &actor_id), place_id);
}

#[then(regex = r"^(?P<actor>\S+) (?P<has>has|does not have) flag (?P<flag>\S+)$")]
fn has_flag(world: &mut World, actor: String, has: String, flag: String) {
    let pack = find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let actor_id = resolve_id(&defs, &actor);
    let flags = read_flags(&now, &actor_id);
    assert_eq!(flags.contains(&flag), has == "has", "{actor_id}: {flags:?}");
}

/// `help` lists the exits of this same view, so it hides what the view hides.
#[then(expr = "rowan's view does not list the trapdoor")]
fn the_view_hides_the_trapdoor(world: &mut World) {
    let view = read_player_text(world);
    assert!(!view.contains("trapdoor"), "the view listed it\n{view}");
    assert!(view.contains("stairs"), "the view hid the stairs\n{view}");
}
