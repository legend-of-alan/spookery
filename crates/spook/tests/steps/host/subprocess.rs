use std::io::Read;
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use spookery::protocol;

use super::{attach, find_live_mut};
use crate::support;
use crate::World;

pub(crate) struct Launch {
    command_line: String,
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    stderr: Arc<Mutex<String>>,
    stderr_drain: Option<JoinHandle<()>>,
}

/// A `spook run` host started as a child process, with its game and MCP addresses.
pub struct Subprocess {
    pub game: SocketAddr,
    pub mcp_addr: SocketAddr,
    pub(crate) process: support::Process,
}

pub(crate) async fn listen(world: &mut World, pack: &Path) {
    listen_with_flags(world, pack, &[]).await;
}

/// Starts `spook run` on `pack` with `flags` after its loopback address, as `listen` does.
pub(crate) async fn listen_with_flags(world: &mut World, pack: &Path, flags: &[&str]) {
    let mut flag_args = vec!["--addr", "127.0.0.1:0"];
    flag_args.extend(flags);
    let _ = run_with_flags(
        world,
        env!("CARGO_TARGET_TMPDIR").as_ref(),
        pack,
        &flag_args,
    )
    .await;
}

/// Starts `spook run` on `pack` in `dir`, where it writes its `logs/`, waits for its
/// addresses and makes it the live host. Returns the game and MCP ports.
pub(crate) async fn run_with_flags(
    world: &mut World,
    dir: &Path,
    pack: &Path,
    flags: &[&str],
) -> (u16, u16) {
    drop(world.live.take());
    let running = wait_addrs(spawn(dir, pack, flags)).await;
    let ports = (running.game.port(), running.mcp_addr.port());
    attach(world, pack, running.game, running.mcp_addr).process = Some(running.process);
    ports
}

/// Starts `spook run` on `pack` in `dir`, where it writes its `logs/`.
pub(crate) fn spawn(dir: &Path, pack: &Path, flags: &[&str]) -> Launch {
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
    Launch {
        command_line: format!("spook {}", args.join(" ")),
        child,
        stdin,
        stdout,
        stderr,
        stderr_drain: Some(stderr_drain),
    }
}

pub(crate) async fn wait_addrs(launch: Launch) -> Subprocess {
    let (launch, game, mcp_addr, seen) = expect_addrs(launch).await;
    let stdout = Arc::new(Mutex::new(seen));
    let stdout_drain = support::drain(launch.stdout, Arc::clone(&stdout));
    Subprocess {
        game,
        mcp_addr,
        process: support::Process {
            command_line: launch.command_line,
            child: launch.child,
            stdin: launch.stdin,
            stdout,
            stderr: launch.stderr,
            drains: launch
                .stderr_drain
                .into_iter()
                .chain([stdout_drain])
                .collect(),
        },
    }
}

/// Reads the launched host's stdout up to its `listening` line, and gives the launch back with
/// the two addresses and the text so far. Panics if the host exits first.
async fn expect_addrs(mut launch: Launch) -> (Launch, SocketAddr, SocketAddr, String) {
    let (stdout, report) = read_addrs(launch.stdout).await;
    launch.stdout = stdout;
    match report {
        Ok((game, mcp_addr, seen)) => (launch, game, mcp_addr, seen),
        Err(got) => {
            let status = launch
                .child
                .wait()
                .unwrap_or_else(|err| panic!("wait: {err}"));
            if let Some(drain) = launch.stderr_drain.take() {
                let _ = drain.join();
            }
            panic!(
                "spook run exited {status} before it reported its ports\nstdout:\n{got}\nstderr:\n{}",
                support::read_text(&launch.stderr)
            );
        }
    }
}

/// Reads the host's stdout up to its `listening` line, on a blocking thread, and gives the
/// reader back with the two addresses and the text so far. `Err` is the text before stdout
/// closed without one.
pub(super) async fn read_addrs<T: Read + Send + 'static>(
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

/// The listening line `spook run` wrote, as the addresses it bound.
pub(crate) fn parse_addrs(stdout: &str) -> (SocketAddr, SocketAddr) {
    stdout
        .lines()
        .find_map(parse_addrs_line)
        .unwrap_or_else(|| panic!("no listening line\n{stdout}"))
}

fn parse_addrs_line(line: &str) -> Option<(SocketAddr, SocketAddr)> {
    let addrs: protocol::Addrs = serde_json::from_str(line.trim()).ok()?;
    Some((addrs.game.parse().ok()?, addrs.mcp.parse().ok()?))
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
/// Windows), and returns its exit status and stderr. Connections stay open. `None` when no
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

pub(crate) async fn run(world: &mut World, args: &[&str]) {
    let (status, stdout, stderr) = support::run_spook(args).await;
    world.exit_code = status.code();
    world.stdout = stdout;
    world.stderr = stderr;
}
