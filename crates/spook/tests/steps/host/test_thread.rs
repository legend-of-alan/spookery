use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::{attach, find_gm, find_live, read_printed_game_addr, wait, Connection};
use crate::support;
use crate::World;

/// Sent from a step to a thread whose runtime's clock is paused: how far to move it, and the
/// reply once it has moved.
pub(crate) type Advance = (Duration, tokio::sync::oneshot::Sender<()>);

/// `serve` on its own thread, on a current-thread runtime whose clock starts paused and
/// moves only on `advance`.
pub struct InProcess {
    pub stdout: Arc<Mutex<String>>,
    pub stderr: Arc<Mutex<String>>,
    advance: tokio::sync::mpsc::UnboundedSender<Advance>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    /// The thread that reads what the host prints into `stdout`, until the host ends.
    pub(crate) stdout_drain: Option<JoinHandle<()>>,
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
    let (out_reader, out_writer) = std::io::pipe().unwrap_or_else(|err| panic!("pipe: {err}"));
    let stderr = Arc::new(Mutex::new(String::new()));
    let loopback: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let mut config = spookery_host::Config::new(loopback);
    config.out = Box::new(out_writer);
    let (advance, mut advances) = tokio::sync::mpsc::unbounded_channel::<Advance>();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let thread_stderr = Arc::clone(&stderr);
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
                thread_stderr
                    .lock()
                    .unwrap()
                    .push_str(&format!("serve: {err}\n"));
            }
        });
    });
    let (out_reader, report) = read_printed_game_addr(out_reader).await;
    let (game_addr, seen) = match report {
        Ok(report) => report,
        Err(got) => {
            let _ = thread.join();
            let stderr = support::read_text(&stderr);
            panic!("serve ended before it reported its port\nstdout:\n{got}\nstderr:\n{stderr}");
        }
    };
    let stdout = Arc::new(Mutex::new(seen));
    let stdout_drain = support::drain(out_reader, Arc::clone(&stdout));
    attach(world, pack, game_addr).in_process = Some(InProcess {
        stdout,
        stderr,
        advance,
        stop: Some(stop),
        thread: Some(thread),
        stdout_drain: Some(stdout_drain),
    });
}

/// Moves the in-process host's paused clock forward. The host runs what is due by then before the
/// next request it handles, so the next `read_presence` is the barrier before reading the save or
/// journal.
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

/// The docks pack's `heartbeat_ms`.
pub(crate) const HEARTBEAT: Duration = Duration::from_millis(600);

/// Waits until the host has handled everything sent to it before this, by opening a connection
/// that claims nothing, reading its login and closing it.
pub(crate) async fn settle(world: &World) {
    let connection = Connection::open(find_live(world).game_port, "player").await;
    wait::text_after(&connection.text, 0, "\"kind\":\"login\"").await;
    connection.close().await;
}

/// Moves the in-process host's clock to its next heartbeat, and waits until the host has handled it.
pub(crate) async fn run_heartbeat(world: &World) {
    settle(world).await;
    advance(world, HEARTBEAT).await;
    settle(world).await;
}

/// Runs the next heartbeat, and returns the `round` message the GM got.
pub(crate) async fn run_gm_round(world: &World) -> String {
    let gm_text = &find_gm(world).text;
    let offset = find_gm(world).text_offset();
    run_heartbeat(world).await;
    let text = wait::text_after(gm_text, offset, "\"kind\":\"round\"").await;
    let round = text
        .lines()
        .find(|line| line.contains("\"kind\":\"round\""));
    round.unwrap_or_else(|| panic!("{text}")).to_string()
}
