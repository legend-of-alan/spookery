//! Connect `spookery_agent::run` to the host as the GM over the WebSocket connection.

use std::io::Write;
use std::net::SocketAddr;

use spookery_agent::{connection, Model};
use spookery_client_net::ws;
use spookery_protocol::{ClientMessage, HostMessage};
use tokio::sync::Mutex;

/// Connect as the GM on the game port at `addr` and play each turn through `model` until
/// the host closes the connection. `listening` and each warning go to `out`, one line each.
pub async fn play(
    addr: SocketAddr,
    model: impl Model,
    out: impl Write + Send + 'static,
) -> Result<(), spookery_agent::Error> {
    let (connection, _hello) = ws::Connection::open(addr, "gm")
        .await
        .map_err(|err| spookery_agent::Error::Connection(to_connection_error(err)))?;
    let out = std::sync::Mutex::new(out);
    let report = move |line: &str| {
        let mut out = out.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    };
    spookery_agent::run(model, GmConnection(Mutex::new(connection)), report).await
}

/// The GM's connection, shared by `&self` one call at a time.
struct GmConnection(Mutex<ws::Connection>);

impl spookery_agent::Connection for GmConnection {
    async fn send(&self, message: ClientMessage) -> Result<(), connection::Error> {
        let mut connection = self.0.lock().await;
        connection
            .send_message(&message)
            .await
            .map_err(to_connection_error)
    }

    async fn recv(&self) -> Option<Result<HostMessage, connection::Error>> {
        let mut connection = self.0.lock().await;
        Some(connection.recv().await?.map_err(to_connection_error))
    }
}

/// The agent's `connection::Error` for a failed connection, with the line `spook` prints for it.
fn to_connection_error(err: ws::Error) -> connection::Error {
    connection::Error(err.to_string())
}
