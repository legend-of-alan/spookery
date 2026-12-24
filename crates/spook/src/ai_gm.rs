//! Connect `spookery_agent::run` to the host as the GM over the WebSocket connection. A dropped
//! connection opens again and takes the GM claim back by its token.

use std::collections::VecDeque;
use std::io::Write;
use std::net::SocketAddr;

use spookery_agent::{connection, Model};
use spookery_client_net::ws;
use spookery_protocol::{ClientMessage, HostMessage, HostPayload};
use tokio::sync::Mutex;

/// Connect as the GM on the game port at `addr` and run each turn through `model` until
/// the host closes the connection and the GM claim cannot be taken back. `listening` and each
/// warning go to `out`, one line each.
pub async fn run(
    addr: SocketAddr,
    model: impl Model,
    out: impl Write + Send + 'static,
) -> Result<(), spookery_agent::Error> {
    let (connection, login) = ws::Connection::open(addr, "gm")
        .await
        .map_err(|err| spookery_agent::Error::Connection(to_connection_error(err)))?;
    let claim_token = match &login.payload {
        HostPayload::Login { token, .. } => token.clone(),
        _ => String::new(),
    };
    let out = std::sync::Mutex::new(out);
    let report = move |line: &str| {
        let mut out = out.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    };
    let gm_connection = GmConnection {
        addr,
        claim_token,
        state: Mutex::new(ConnectionState {
            connection,
            last_seq: 0,
            awaited_reply_id: None,
            unread_messages: VecDeque::from([login]),
        }),
    };
    spookery_agent::run(model, gm_connection, report).await
}

/// The GM's connection, shared by `&self` one call at a time. When it drops between commands,
/// it opens `/gm` again at `addr` and takes the GM claim back with `claim_token`.
struct GmConnection {
    addr: SocketAddr,
    claim_token: String,
    state: Mutex<ConnectionState>,
}

/// The open connection, and what the GM read on it.
struct ConnectionState {
    connection: ws::Connection,
    /// The `seq` of the last message handed to the agent.
    last_seq: u64,
    /// The id of the command sent last, until its reply is handed to the agent.
    awaited_reply_id: Option<String>,
    /// The login not yet handed to the agent, then the messages the claim by token caught up
    /// on, its `status` reply last.
    unread_messages: VecDeque<HostMessage>,
}

impl ConnectionState {
    /// Hands `message` to the agent, noting its `seq` and whether it answers the command sent.
    fn hand_over(&mut self, message: HostMessage) -> HostMessage {
        self.last_seq = message.seq.unwrap_or(self.last_seq);
        if message.reply_to.is_some() && message.reply_to == self.awaited_reply_id {
            self.awaited_reply_id = None;
        }
        message
    }
}

impl spookery_agent::Connection for GmConnection {
    async fn send(&self, message: ClientMessage) -> Result<(), connection::Error> {
        let mut state = self.state.lock().await;
        state.awaited_reply_id = message.id.clone();
        state
            .connection
            .send_message(&message)
            .await
            .map_err(to_connection_error)
    }

    /// The next message. A connection that drops while no reply is awaited opens again and
    /// takes the GM claim back, and its catch-up comes next. A drop while a reply is awaited
    /// ends the run, since that command's reply is lost.
    async fn recv(&self) -> Option<Result<HostMessage, connection::Error>> {
        let mut state = self.state.lock().await;
        loop {
            if let Some(message) = state.unread_messages.pop_front() {
                return Some(Ok(state.hand_over(message)));
            }
            match state.connection.recv().await {
                Some(Ok(message)) => return Some(Ok(state.hand_over(message))),
                Some(Err(ws::Error::Io(_))) | None
                    if state.awaited_reply_id.is_none() && !self.claim_token.is_empty() =>
                {
                    let claimed = ws::Connection::claim_gm_by_token(
                        self.addr,
                        &self.claim_token,
                        state.last_seq,
                    )
                    .await;
                    match claimed {
                        Ok((connection, messages)) => {
                            state.connection = connection;
                            state.unread_messages = messages.into();
                        }
                        Err(ws::Error::Open(error)) => {
                            tracing::debug!(%error, "could not connect to the host again");
                            return None;
                        }
                        Err(err) => return Some(Err(to_connection_error(err))),
                    }
                }
                Some(Err(err)) => return Some(Err(to_connection_error(err))),
                None => return None,
            }
        }
    }
}

/// The agent's `connection::Error` for a failed connection, with the line `spook` prints for it.
fn to_connection_error(err: ws::Error) -> connection::Error {
    connection::Error(err.to_string())
}
