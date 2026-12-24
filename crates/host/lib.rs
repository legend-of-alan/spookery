//! The Spookery host: bind the game port, then run `Host`, the one owner of the session.

mod assets;
mod connection;
mod gm;
mod host;
mod limits;
mod message_payload;
mod wake_timer;
mod ws;

pub use host::read_clock_unix_secs;

use std::future::Future;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::time::Duration;

use spookery_engine::{Diagnostic, Reason};
use spookery_protocol as protocol;

use host::{Host, Request};

#[derive(Debug)]
pub enum Error {
    Reason(Reason),
    Io(io::Error),
    /// The pack declares assets it cannot serve.
    Assets(Vec<Diagnostic>),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reason(code) => write!(f, "{code}"),
            Self::Io(err) => write!(f, "{err}"),
            Self::Assets(diagnostics) => {
                let lines: Vec<String> = diagnostics.iter().map(Diagnostic::to_string).collect();
                f.write_str(&lines.join("\n"))
            }
        }
    }
}

pub struct Config {
    pub addr: SocketAddr,
    pub first_message_timeout: Duration,
    pub out: Box<dyn Write + Send>,
}

impl Config {
    pub fn new(addr: SocketAddr) -> Self {
        Self {
            addr,
            first_message_timeout: limits::FIRST_MESSAGE_TIMEOUT,
            out: Box::new(io::sink()),
        }
    }
}

/// Bind the game port, report it and serve on the caller's runtime until
/// `shutdown` resolves. `session` owns the pack lock until the host ends.
/// Returns the host's result. A pack whose assets do not pass `spook check` is refused before the
/// port is bound. A host that ends on its own, on a store error, ends `serve` too.
pub async fn serve(
    session: spookery_engine::Session,
    mut config: Config,
    shutdown: impl Future<Output = ()>,
) -> Result<(), Error> {
    let served_bundle = assets::build_bundle(&session)?;
    let asset_bundle = served_bundle.as_ref().map(|bundle| bundle.summary.clone());
    let listener = tokio::net::TcpListener::bind(config.addr)
        .await
        .map_err(Error::Io)?;
    let game_addr = listener.local_addr().map_err(Error::Io)?;
    let time = &session.defs().world.time;
    let idle_rounds = time.idle_rounds;
    let idle_period = std::time::Duration::from_secs(time.round_every_real_seconds);
    let first_wait = idle_rounds.then(|| tokio::time::sleep(idle_period));
    print_game_addr(&mut *config.out, game_addr)?;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(ws::serve(
        listener,
        tx.clone(),
        config.first_message_timeout,
        assets::build_router(served_bundle),
    ));
    let (wake_timer_restart_tx, wake_timer_restart_rx) = tokio::sync::watch::channel(0u64);
    if let Some(first_wait) = first_wait {
        tasks.spawn(wake_timer::run(
            tx.clone(),
            wake_timer_restart_rx,
            idle_period,
            first_wait,
        ));
    }
    let reconnect_timer_tx = tx.clone();
    let mut host_task = tokio::task::spawn_blocking(move || {
        Host::new(
            session,
            asset_bundle,
            wake_timer_restart_tx,
            reconnect_timer_tx,
            config.out,
        )
        .run(rx)
    });
    let done = tokio::select! {
        done = &mut host_task => done,
        () = shutdown => {
            let _ = tx.send(Request::Stop);
            host_task.await
        }
    };
    done.unwrap_or(Err(Error::Reason(Reason::NotInSpec)))
}

fn print_game_addr(out: &mut dyn Write, game_addr: SocketAddr) -> Result<(), Error> {
    let line = serde_json::to_string(&protocol::GameAddr {
        game: game_addr.to_string(),
    })
    .map_err(|err| Error::Io(err.into()))?;
    writeln!(out, "{line}")
        .and_then(|()| out.flush())
        .map_err(Error::Io)
}
