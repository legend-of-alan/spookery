//! The two adapters a trial hands `spookery_agent::run`: the GM's model and its connection to
//! the host. The connection keeps its transcript, and the model counts the turns that ended.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::json;
use spookery_agent::{connection, model, CompletionError, ToolCall};
use spookery_client_net::ws;
use spookery_model::http_model::HttpModel;
use spookery_protocol::{ClientMessage, HostMessage};
use tokio::sync::watch;

/// Passes the agent's model calls to `HttpModel` and counts the turns that ended. A reply with no
/// tool calls, or a failed call, ends its turn. A turn the agent's call limit stopped is never
/// counted.
pub(crate) struct Model {
    pub(crate) http_model: Arc<HttpModel>,
    pub(crate) ended_turn_count_tx: watch::Sender<u32>,
}

impl spookery_agent::Model for Model {
    async fn request_tool_calls(
        &self,
        messages: &[model::Message],
    ) -> Result<Vec<ToolCall>, CompletionError> {
        let reply = self.http_model.request_tool_calls(messages).await;
        if reply.as_ref().map_or(true, Vec::is_empty) {
            self.ended_turn_count_tx.send_modify(|count| *count += 1);
        }
        reply
    }
}

/// Connects the agent to the host's game port as the GM, shared by `&self` one call at a time.
/// It appends each message it sends and reads to the transcript.
pub(crate) struct Connection {
    connection: tokio::sync::Mutex<ws::Connection>,
    transcript: Arc<Mutex<Vec<String>>>,
    /// The host's login, handed to the agent before any other message.
    login: Mutex<Option<HostMessage>>,
}

impl Connection {
    /// Opens the GM's connection on `game_addr`. Each message goes to `transcript` as one JSON
    /// line in the `crates/protocol/sessions/recorded.jsonl` shape, the host's login first.
    pub(crate) async fn open(
        game_addr: SocketAddr,
        transcript: Arc<Mutex<Vec<String>>>,
    ) -> Result<Self, String> {
        let (ws_connection, login) = (ws::Connection::open(game_addr, "gm").await)
            .map_err(|err| format!("the GM could not connect: {err}"))?;
        let connection = Self {
            connection: tokio::sync::Mutex::new(ws_connection),
            transcript,
            login: Mutex::new(Some(login.clone())),
        };
        connection.append_to_transcript("get", &login);
        Ok(connection)
    }

    /// Appends `message` to the transcript under `direction`, `send` or `get`.
    fn append_to_transcript(&self, direction: &str, message: &impl Serialize) {
        let line = json!({"connection": "gm", direction: message}).to_string();
        self.transcript.lock().expect("transcript").push(line);
    }
}

impl spookery_agent::Connection for Connection {
    async fn send(&self, message: ClientMessage) -> Result<(), connection::Error> {
        self.append_to_transcript("send", &message);
        let mut connection = self.connection.lock().await;
        (connection.send_message(&message).await).map_err(to_connection_error)
    }

    async fn recv(&self) -> Option<Result<HostMessage, connection::Error>> {
        if let Some(login) = self.login.lock().expect("login").take() {
            return Some(Ok(login));
        }
        let mut connection = self.connection.lock().await;
        let message = match connection.recv().await? {
            Ok(message) => message,
            Err(err) => return Some(Err(to_connection_error(err))),
        };
        self.append_to_transcript("get", &message);
        Some(Ok(message))
    }
}

/// The agent's `connection::Error` for a failed connection.
fn to_connection_error(err: ws::Error) -> connection::Error {
    connection::Error(err.to_string())
}
