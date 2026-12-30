//! Connect `spookery_agent::run` to the host as the GM over the WebSocket connection. A dropped
//! connection opens again and takes the GM claim back by its token.

use std::collections::VecDeque;
use std::io::Write;
use std::net::SocketAddr;

use spookery_agent::{connection, Model};
use spookery_client_net::ws;
use spookery_protocol::{ClientMessage, HostMessage, HostPayload};
use tokio::sync::Mutex;
use tokio::time::{error::Elapsed, Instant};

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

    /// The next message read but not yet handed to the agent.
    fn pop_unread(&mut self) -> Option<HostMessage> {
        let message = self.unread_messages.pop_front()?;
        Some(self.hand_over(message))
    }
}

impl GmConnection {
    /// Hands over `next_message`, read from `state`'s connection. When that says the connection
    /// dropped while no reply is awaited, it opens again and takes the GM claim back, and the first
    /// message of its catch-up is next. A drop while a reply is awaited ends the run, since that
    /// command's reply is lost.
    async fn hand_over_or_reconnect(
        &self,
        state: &mut ConnectionState,
        next_message: Option<Result<HostMessage, ws::Error>>,
    ) -> Option<Result<HostMessage, connection::Error>> {
        match next_message {
            Some(Ok(message)) => Some(Ok(state.hand_over(message))),
            Some(Err(ws::Error::Io(_))) | None
                if state.awaited_reply_id.is_none() && !self.claim_token.is_empty() =>
            {
                let claimed =
                    ws::Connection::claim_gm_by_token(self.addr, &self.claim_token, state.last_seq)
                        .await;
                match claimed {
                    Ok((connection, messages)) => {
                        state.connection = connection;
                        state.unread_messages = messages.into();
                        state.pop_unread().map(Ok)
                    }
                    Err(ws::Error::Open(error)) => {
                        tracing::debug!(%error, "could not connect to the host again");
                        None
                    }
                    Err(err) => Some(Err(to_connection_error(err))),
                }
            }
            Some(Err(err)) => Some(Err(to_connection_error(err))),
            None => None,
        }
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

    /// The next message, reconnecting as `hand_over_or_reconnect` says.
    async fn recv(&self) -> Option<Result<HostMessage, connection::Error>> {
        let mut state = self.state.lock().await;
        if let Some(message) = state.pop_unread() {
            return Some(Ok(message));
        }
        let next_message = state.connection.recv().await;
        self.hand_over_or_reconnect(&mut state, next_message).await
    }

    /// `deadline` ends only the wait for the open connection. A reconnect under way runs to its end.
    async fn recv_deadline(
        &self,
        deadline: Instant,
    ) -> Result<Option<Result<HostMessage, connection::Error>>, Elapsed> {
        let mut state = self.state.lock().await;
        if let Some(message) = state.pop_unread() {
            return Ok(Some(Ok(message)));
        }
        let next_message = tokio::time::timeout_at(deadline, state.connection.recv()).await?;
        Ok(self.hand_over_or_reconnect(&mut state, next_message).await)
    }
}

/// The agent's `connection::Error` for a failed connection, with the line `spook` prints for it.
fn to_connection_error(err: ws::Error) -> connection::Error {
    connection::Error(err.to_string())
}
