//! The two adapters a trial hands `spookery_agent::run`: the GM's model and its connection to
//! the host. Between them they keep the GM connection's transcript and count the turns that
//! ended.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use serde_json::json;
use spookery_agent::{connection, model, CompletionError, ToolCall};
use spookery_client_net::ws;
use spookery_model::http_model::HttpModel;
use spookery_protocol::{ClientMessage, HostMessage};
use tokio::sync::watch;

/// The GM turns that ended, which `gm::Model` and `gm::Connection` both update. A model reply
/// with no tool calls, or a failed call, ends its turn. The turn is counted when the agent next
/// reads with no command in flight or starts its next turn, so any commit the turn ends with
/// is already in the transcript. A turn the agent's call limit stopped is never counted.
#[derive(Default)]
pub(crate) struct TurnEnds {
    /// Set when the last model reply ended its turn, until that turn is counted.
    is_ending: AtomicBool,
    count: watch::Sender<u32>,
}

impl TurnEnds {
    /// The number of turns that ended, as it changes.
    pub(crate) fn subscribe(&self) -> watch::Receiver<u32> {
        self.count.subscribe()
    }

    fn count_if_ending(&self) {
        if self.is_ending.swap(false, Ordering::Relaxed) {
            self.count.send_modify(|count| *count += 1);
        }
    }
}

/// Passes the agent's model calls to `HttpModel`, noting in `TurnEnds` the turn ends each
/// reply shows.
pub(crate) struct Model {
    pub(crate) http_model: Arc<HttpModel>,
    pub(crate) turn_ends: Arc<TurnEnds>,
}

impl spookery_agent::Model for Model {
    async fn request_tool_calls(
        &self,
        messages: &[model::Message],
    ) -> Result<Vec<ToolCall>, CompletionError> {
        if let Some(model::Message::User { .. }) = messages.last() {
            self.turn_ends.count_if_ending();
        }
        let reply = self.http_model.request_tool_calls(messages).await;
        let is_ending = reply.as_ref().map_or(true, Vec::is_empty);
        self.turn_ends.is_ending.store(is_ending, Ordering::Relaxed);
        reply
    }
}

/// Connects the agent to the host's game port as the GM, shared by `&self` one call at a time.
/// It appends each message it sends and reads to the transcript.
pub(crate) struct Connection {
    connection: tokio::sync::Mutex<ws::Connection>,
    transcript: Arc<Mutex<Vec<String>>>,
    /// The id of the message sent last, until its reply is read.
    unanswered_message_id: Mutex<Option<String>>,
    turn_ends: Arc<TurnEnds>,
    /// The host's login, handed to the agent before any other message.
    login: Mutex<Option<HostMessage>>,
}

impl Connection {
    /// Opens the GM's connection on `game_addr`. Each message goes to `transcript` as one JSON
    /// line in the `crates/protocol/sessions/recorded.jsonl` shape, the host's login first.
    pub(crate) async fn open(
        game_addr: SocketAddr,
        transcript: Arc<Mutex<Vec<String>>>,
        turn_ends: Arc<TurnEnds>,
    ) -> Result<Self, String> {
        let (ws_connection, login) = (ws::Connection::open(game_addr, "gm").await)
            .map_err(|err| format!("the GM could not connect: {err}"))?;
        let connection = Self {
            connection: tokio::sync::Mutex::new(ws_connection),
            transcript,
            unanswered_message_id: Mutex::default(),
            turn_ends,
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

    fn lock_unanswered_message_id(&self) -> MutexGuard<'_, Option<String>> {
        self.unanswered_message_id
            .lock()
            .expect("unanswered message id")
    }
}

impl spookery_agent::Connection for Connection {
    async fn send(&self, message: ClientMessage) -> Result<(), connection::Error> {
        self.append_to_transcript("send", &message);
        self.lock_unanswered_message_id().clone_from(&message.id);
        let mut connection = self.connection.lock().await;
        (connection.send_message(&message).await).map_err(to_connection_error)
    }

    async fn recv(&self) -> Option<Result<HostMessage, connection::Error>> {
        if let Some(login) = self.login.lock().expect("login").take() {
            return Some(Ok(login));
        }
        if self.lock_unanswered_message_id().is_none() {
            self.turn_ends.count_if_ending();
        }
        let mut connection = self.connection.lock().await;
        let message = match connection.recv().await? {
            Ok(message) => message,
            Err(err) => return Some(Err(to_connection_error(err))),
        };
        self.append_to_transcript("get", &message);
        let mut unanswered_message_id = self.lock_unanswered_message_id();
        if message.reply_to.is_some() && message.reply_to == *unanswered_message_id {
            unanswered_message_id.take();
        }
        Some(Ok(message))
    }
}

/// The agent's `connection::Error` for a failed connection.
fn to_connection_error(err: ws::Error) -> connection::Error {
    connection::Error(err.to_string())
}
