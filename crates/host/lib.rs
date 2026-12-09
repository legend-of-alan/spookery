//! The Spookery host: bind the game port's WebSocket endpoint and the MCP endpoint,
//! then run `Host`, the one owner of the session.

mod connection;
mod gm;
mod host;
mod limits;
mod mcp;
mod message_payload;
mod wake_timer;
mod ws;

use std::future::Future;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Duration;

use spookery_engine::Reason;
use spookery_protocol as protocol;

use host::{Host, Request};

#[derive(Debug)]
pub enum Error {
    Reason(Reason),
    Io(io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reason(code) => write!(f, "{code}"),
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

pub struct Config {
    pub addr: SocketAddr,
    pub mcp_addr: Option<SocketAddr>,
    pub first_message_timeout: Duration,
    pub out: Box<dyn Write + Send>,
    /// The divergence the verification that opened the pack found. The host reports it on `out`
    /// first, and not again.
    pub resume_divergence: Option<spookery_engine::Divergence>,
}

impl Config {
    pub fn new(addr: SocketAddr) -> Self {
        Self {
            addr,
            mcp_addr: None,
            first_message_timeout: limits::FIRST_MESSAGE_TIMEOUT,
            out: Box::new(io::sink()),
            resume_divergence: None,
        }
    }
}

/// Bind both ports, report them and serve on the caller's runtime until
/// `shutdown` resolves. `session` owns the pack lock until the host ends.
/// Returns the host's result. A host that ends on its own, on a store error, ends `serve` too.
pub async fn serve(
    session: spookery_engine::Session,
    mut config: Config,
    shutdown: impl Future<Output = ()>,
) -> Result<(), Error> {
    let listener = bind(config.addr).await?;
    let mcp_listener = bind(build_mcp_bind_addr(config.addr, config.mcp_addr)?).await?;
    let game = listener.local_addr().map_err(Error::Io)?;
    let mcp_addr = mcp_listener.local_addr().map_err(Error::Io)?;
    let idle_rounds = session.budget().idle_rounds;
    let idle_period = std::time::Duration::from_secs(session.budget().round_every_real_seconds);
    let first_wait = idle_rounds.then(|| tokio::time::sleep(idle_period));
    print_addrs(&mut *config.out, game, mcp_addr)?;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut tasks = tokio::task::JoinSet::new();
    let next_conn_id = Arc::new(AtomicU64::new(1));
    tasks.spawn(ws::serve(
        listener,
        tx.clone(),
        Arc::clone(&next_conn_id),
        config.first_message_timeout,
    ));
    tasks.spawn(mcp::serve(mcp_listener, tx.clone(), next_conn_id));
    let (wake_timer_restart_tx, wake_timer_restart_rx) = tokio::sync::watch::channel(0u64);
    if let Some(first_wait) = first_wait {
        tasks.spawn(wake_timer::run(
            tx.clone(),
            wake_timer_restart_rx,
            idle_period,
            first_wait,
        ));
    }
    let mut host_task = tokio::task::spawn_blocking(move || {
        let mut host = Host::new(session, wake_timer_restart_tx, config.out);
        if let Some(divergence) = config.resume_divergence {
            host.report_divergence(divergence);
        }
        host.run(rx)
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

async fn bind(addr: SocketAddr) -> Result<tokio::net::TcpListener, Error> {
    tokio::net::TcpListener::bind(addr).await.map_err(Error::Io)
}

/// The MCP address to bind. A fixed game port keeps the next port. Port 0, on
/// the game address or on `--mcp-addr`, asks the OS for a port of its own.
fn build_mcp_bind_addr(
    game: SocketAddr,
    mcp_addr: Option<SocketAddr>,
) -> Result<SocketAddr, Error> {
    if let Some(mcp_addr) = mcp_addr {
        return Ok(mcp_addr);
    }
    if game.port() == 0 {
        return Ok(SocketAddr::new(game.ip(), 0));
    }
    protocol::default_mcp_addr(game).ok_or(Error::Reason(Reason::NotInSpec))
}

fn print_addrs(out: &mut dyn Write, game: SocketAddr, mcp_addr: SocketAddr) -> Result<(), Error> {
    let line = serde_json::to_string(&protocol::Addrs {
        game: game.to_string(),
        mcp: mcp_addr.to_string(),
    })
    .map_err(|err| Error::Io(err.into()))?;
    writeln!(out, "{line}")
        .and_then(|()| out.flush())
        .map_err(Error::Io)
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use super::build_mcp_bind_addr;

    fn build_addr(port: u16) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
    }

    #[test]
    fn a_fixed_game_port_uses_the_next_port() {
        assert_eq!(
            build_mcp_bind_addr(build_addr(9737), None).ok(),
            Some(build_addr(9738))
        );
    }

    #[test]
    fn port_zero_asks_for_an_mcp_port_of_its_own() {
        assert_eq!(
            build_mcp_bind_addr(build_addr(0), None).ok(),
            Some(build_addr(0))
        );
    }

    #[test]
    fn an_explicit_mcp_addr_wins() {
        assert_eq!(
            build_mcp_bind_addr(build_addr(0), Some(build_addr(9))).ok(),
            Some(build_addr(9))
        );
        assert_eq!(
            build_mcp_bind_addr(build_addr(9737), Some(build_addr(0))).ok(),
            Some(build_addr(0))
        );
    }

    #[test]
    fn the_last_port_has_no_next_port() {
        assert!(build_mcp_bind_addr(build_addr(65535), None).is_err());
    }
}
