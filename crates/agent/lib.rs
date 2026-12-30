//! The Spookery AI GM. `run` connects as the GM and runs each turn as a loop that
//! awaits two adapters the client implements: a `Model` and a `Connection`. It reads the
//! host's one ordered stream and decides from everything up to the last `seq` it read.

pub mod connection;
mod context;
pub mod model;
mod observation;
pub mod tool;
mod turn;

use std::fmt;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{json, Value};
use spookery_protocol as protocol;
use tokio::time::Instant;

pub use crate::connection::Connection;
use crate::context::ClientState;
pub use crate::model::{CompletionError, Model, ToolCall};
use crate::protocol::{ClientMessage, HostMessage, HostPayload, Refusal};
pub use crate::tool::TOOLS;

/// How long an idle agent keeps reading after the first message that starts a turn, so that what
/// happens close together shares one turn.
pub const SETTLE: Duration = Duration::from_millis(1000);

/// Why `run` stopped before the host closed the connection. Display is the line the client prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The host refused the agent's first `status`. Display is the refusal as JSON.
    Refused(Refusal),
    /// The `status` reply was some other payload.
    Unexpected,
    /// The connection could not be opened, or failed between turns.
    Connection(connection::Error),
    /// No reply to the command `command_id` was read, so the host may have applied it.
    Unanswered { command_id: String },
    /// The model did not answer in time.
    ModelTimedOut,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(refusal) => {
                f.write_str(&serde_json::to_string(refusal).map_err(|_| fmt::Error)?)
            }
            Error::Unexpected => f.write_str("unexpected status reply"),
            Error::Connection(err) => err.fmt(f),
            Error::Unanswered { command_id } => write!(
                f,
                "no reply was read to {command_id}, so the host may have applied it; restart spook ai-gm to read the host's state again"
            ),
            Error::ModelTimedOut => f.write_str("the GM turn stopped: the model call timed out"),
        }
    }
}

impl std::error::Error for Error {}

/// Connects as the GM and runs turns until the host closes the connection. `report` gets "listening"
/// and each warning, one line each.
pub async fn run<M: Model, Conn: Connection>(
    model: M,
    connection: Conn,
    report: impl Fn(&str) + Send + Sync + 'static,
) -> Result<(), Error> {
    let agent = Agent {
        model,
        connection,
        report: Box::new(report),
        state: Mutex::default(),
        last_message_number: AtomicU64::new(0),
        command_id_in_flight: Mutex::new(None),
        is_closed: AtomicBool::new(false),
    };
    match agent.send_command("status", json!({})).await {
        Ok(HostPayload::Status(status)) => agent.state().init(*status),
        Ok(HostPayload::Refused(refusal)) => return Err(Error::Refused(refusal)),
        Ok(_) => return Err(Error::Unexpected),
        Err(err) => return agent.ignore_err_if_closed(err),
    }
    (agent.report)("listening");
    let result = agent.run_turns().await;
    result.or_else(|err| agent.ignore_err_if_closed(err))
}

/// The AI GM on one connection: the adapters, the client state read so far, and the
/// command in flight.
struct Agent<M, Conn> {
    model: M,
    connection: Conn,
    report: Box<dyn Fn(&str) + Send + Sync>,
    state: Mutex<ClientState>,
    /// The number in the last message id.
    last_message_number: AtomicU64,
    /// The id of the command sent whose reply has not been read.
    command_id_in_flight: Mutex<Option<String>>,
    /// Set once the host closed the connection.
    is_closed: AtomicBool,
}

impl<M: Model, Conn: Connection> Agent<M, Conn> {
    fn state(&self) -> MutexGuard<'_, ClientState> {
        self.state.lock().expect("client state")
    }

    fn command_id_in_flight(&self) -> MutexGuard<'_, Option<String>> {
        self.command_id_in_flight.lock().expect("in flight")
    }

    /// Runs turns until the host closes the connection. A cause read while idle starts a turn after
    /// `SETTLE`, and one that came while a turn ran starts the next turn at once.
    async fn run_turns(&self) -> Result<(), Error> {
        loop {
            while !self.state().is_turn_due() {
                let next_message = self.connection.recv().await;
                if self.record_next_message(next_message)?.is_break() {
                    return Ok(());
                }
            }
            if self.read_until(Instant::now() + SETTLE).await?.is_break() {
                return Ok(());
            }
            while self.state().is_turn_due() {
                self.send_command("status", json!({})).await?;
                let turn = self.state().start_turn();
                if let Some((cause, conversation)) = turn {
                    turn::run(self, conversation, cause).await?;
                }
                if self.read_until(Instant::now()).await?.is_break() {
                    return Ok(());
                }
            }
        }
    }

    /// Records every message the host sends by `deadline`, those already here first. Breaks when
    /// the host closed the connection.
    async fn read_until(&self, deadline: Instant) -> Result<ControlFlow<()>, Error> {
        while let Ok(next_message) = self.connection.recv_deadline(deadline).await {
            if self.record_next_message(next_message)?.is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Records `next_message`, what one read between turns returned. Breaks when the host closed
    /// the connection.
    fn record_next_message(
        &self,
        next_message: Option<Result<HostMessage, connection::Error>>,
    ) -> Result<ControlFlow<()>, Error> {
        let Some(message) = next_message.transpose().map_err(Error::Connection)? else {
            return Ok(ControlFlow::Break(()));
        };
        self.state().record_message(&message);
        Ok(ControlFlow::Continue(()))
    }

    /// Sends the command `command_id` with `args`, a JSON object, and reads until its reply. Every
    /// message on the way, the reply included, goes to the client state. A command that can't be
    /// sent, or whose reply can't be read, is `Error::Unanswered`.
    async fn send_command(&self, command_id: &str, args: Value) -> Result<HostPayload, Error> {
        let id = format!(
            "a{}",
            self.last_message_number.fetch_add(1, Ordering::Relaxed) + 1
        );
        let build_unanswered = || Error::Unanswered {
            command_id: command_id.to_string(),
        };
        *self.command_id_in_flight() = Some(command_id.to_string());
        let message = ClientMessage::new(&id, command_id, args);
        self.connection.send(message).await.map_err(|error| {
            tracing::debug!(command_id, %error, "the command could not be sent");
            build_unanswered()
        })?;
        loop {
            let message = match self.connection.recv().await {
                Some(Ok(message)) => message,
                Some(Err(error)) => {
                    tracing::debug!(command_id, %error, "the reply could not be read");
                    return Err(build_unanswered());
                }
                None => {
                    self.is_closed.store(true, Ordering::Relaxed);
                    return Err(build_unanswered());
                }
            };
            self.state().record_message(&message);
            if message.reply_to.as_deref() == Some(id.as_str()) {
                self.command_id_in_flight().take();
                return Ok(message.payload);
            }
        }
    }

    /// How `run` ends once a command or a turn failed with `err`: quietly when the host closed
    /// the connection.
    fn ignore_err_if_closed(&self, err: Error) -> Result<(), Error> {
        if self.is_closed.load(Ordering::Relaxed) {
            return Ok(());
        }
        Err(err)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use super::*;

    const STATUS: &str = r#"{"kind":"status","presence":{"players":1,"actors_present":["pc"]},"world_time":0,"round_index":0,"state_rev":1,"pack_rev":"p","last_round_at":"","queued":[],"actors":[],"pack":{"menu":[],"control_types":{"pc":"pc"},"areas":{},"cast":{}}}"#;
    const VIEW: &str = r#"{"kind":"actor_view","viewer":"pc","area":{"area":"docks","name":"Docks"},"position":[0,0,0],"rotation":"s","actors":[{"id":"pc","name":"Pc","position":[0,0,0],"rotation":"s"}],"notes":[],"items":[],"habits":[]}"#;
    const PLAYER_SAY: &str = r#"{"kind":"say","from":"player:pc","to":"session","text":"ok"}"#;
    /// Read as a failed read rather than as a payload.
    const BROKEN: &str = "broken";
    /// Read as a read that never ends.
    const SILENT: &str = "silent";
    /// Read as the host closing the connection.
    const CLOSED: &str = "closed";

    const PERCEIVE: (&str, &str) = ("perceive", r#"{"scope":{"actor":"pc"}}"#);
    const SAY: (&str, &str) = ("say", r#"{"to":"session","text":"ok"}"#);

    /// What the scripted host sends for one command: `payloads`, the last of them the reply, and
    /// then `later_payloads`, which arrive while the agent waits.
    struct Reply {
        command_id: &'static str,
        payloads: Vec<&'static str>,
        later_payloads: Vec<&'static str>,
    }

    fn build_reply(command_id: &'static str, payloads: &[&'static str]) -> Reply {
        Reply {
            command_id,
            payloads: payloads.to_vec(),
            later_payloads: Vec::new(),
        }
    }

    /// The agent's first status, then a player's speech that starts a turn.
    fn build_status_then_player_say() -> Reply {
        Reply {
            later_payloads: vec![PLAYER_SAY],
            ..build_reply("status", &[STATUS])
        }
    }

    /// A host that answers each command in the order scripted, and closes once every scripted
    /// reply was sent and nothing is left to read.
    #[derive(Default)]
    struct ScriptedConnection {
        replies: Mutex<VecDeque<Reply>>,
        inbox: Mutex<VecDeque<HostMessage>>,
        command_ids: Mutex<Vec<String>>,
        seq: AtomicU64,
    }

    impl ScriptedConnection {
        fn new(replies: Vec<Reply>) -> Arc<Self> {
            Arc::new(Self {
                replies: Mutex::new(replies.into()),
                ..Self::default()
            })
        }

        fn push(&self, payload: &str, reply_to: Option<&str>) {
            let payload = match payload {
                BROKEN | SILENT | CLOSED => json!({"kind": "text", "text": payload}),
                payload => serde_json::from_str(payload).unwrap(),
            };
            self.inbox.lock().unwrap().push_back(HostMessage {
                id: None,
                seq: Some(self.seq.fetch_add(1, Ordering::Relaxed) + 1),
                reply_to: reply_to.map(str::to_string),
                payload: serde_json::from_value(payload).unwrap(),
            });
        }

        /// The ids of the commands sent, but the `status` reads the agent makes on its own.
        fn list_command_ids(&self) -> Vec<String> {
            let command_ids = self.command_ids.lock().unwrap();
            (command_ids.iter())
                .filter(|command_id| *command_id != "status")
                .cloned()
                .collect()
        }
    }

    impl Connection for Arc<ScriptedConnection> {
        async fn send(&self, message: ClientMessage) -> Result<(), connection::Error> {
            let scripted = self.replies.lock().unwrap().pop_front();
            let scripted = scripted.unwrap_or_else(|| panic!("unscripted {:?}", message.payload));
            assert_eq!(
                message.payload.kind, scripted.command_id,
                "{:?}",
                message.payload
            );
            let (reply, before) = scripted.payloads.split_last().unwrap();
            for payload in before {
                self.push(payload, None);
            }
            self.push(reply, message.id.as_deref());
            for payload in &scripted.later_payloads {
                self.push(payload, None);
            }
            self.command_ids.lock().unwrap().push(message.payload.kind);
            Ok(())
        }

        async fn recv(&self) -> Option<Result<HostMessage, connection::Error>> {
            let message = self.inbox.lock().unwrap().pop_front();
            let Some(message) = message else {
                if self.replies.lock().unwrap().is_empty() {
                    return None;
                }
                return std::future::pending().await;
            };
            match &message.payload {
                HostPayload::Text { text } if text == BROKEN => {
                    Some(Err(connection::Error("reset".to_string())))
                }
                HostPayload::Text { text } if text == SILENT => std::future::pending().await,
                HostPayload::Text { text } if text == CLOSED => None,
                _ => Some(Ok(message)),
            }
        }
    }

    /// A model that answers each call with the next scripted tool calls, the `index`th with id
    /// `call_<index>`, and with none once they run out.
    #[derive(Default)]
    struct ScriptedModel {
        replies: Mutex<VecDeque<Vec<(&'static str, &'static str)>>>,
        calls: Mutex<Vec<Vec<model::Message>>>,
    }

    impl ScriptedModel {
        fn new(replies: Vec<Vec<(&'static str, &'static str)>>) -> Arc<Self> {
            Arc::new(Self {
                replies: Mutex::new(replies.into()),
                ..Self::default()
            })
        }

        fn calls(&self) -> Vec<Vec<model::Message>> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Model for Arc<ScriptedModel> {
        async fn request_tool_calls(
            &self,
            messages: &[model::Message],
        ) -> Result<Vec<ToolCall>, CompletionError> {
            self.calls.lock().unwrap().push(messages.to_vec());
            let reply = self.replies.lock().unwrap().pop_front().unwrap_or_default();
            let tool_calls = reply
                .iter()
                .enumerate()
                .map(|(index, (tool_id, arguments))| ToolCall {
                    id: format!("call_{index}"),
                    tool_id: tool_id.to_string(),
                    arguments: arguments.to_string(),
                })
                .collect();
            Ok(tool_calls)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn every_call_in_a_reply_is_answered_before_the_next_ask() {
        let model = ScriptedModel::new(vec![vec![PERCEIVE, ("dance", "{}"), ("say", "[1]")]]);
        let connection = ScriptedConnection::new(vec![
            build_status_then_player_say(),
            build_reply("status", &[STATUS]),
            build_reply("perceive", &[VIEW]),
        ]);
        assert_eq!(
            run(Arc::clone(&model), Arc::clone(&connection), |_| {}).await,
            Ok(())
        );
        let calls = model.calls();
        assert_eq!(calls.len(), 2);
        let results: Vec<(&str, &str)> = calls[1]
            .iter()
            .filter_map(|message| match message {
                model::Message::Tool {
                    tool_call_id,
                    content,
                } => Some((tool_call_id.as_str(), content.as_str())),
                _ => None,
            })
            .collect();
        let ids: Vec<&str> = results.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, ["call_0", "call_1", "call_2"]);
        assert!(results[0].1.contains("\"viewer\":\"pc\""), "{results:?}");
        let refused = r#"{"kind":"refused","code":"SCHEMA"}"#;
        assert_eq!([results[1].1, results[2].1], [refused, refused]);
        assert_eq!(connection.list_command_ids(), ["perceive"]);
    }

    /// A read that fails, and a read the turn's step timeout cuts off.
    #[tokio::test(start_paused = true)]
    async fn a_lost_reply_stops_the_agent_naming_the_command() {
        for lost in [BROKEN, SILENT] {
            let model = ScriptedModel::new(vec![vec![PERCEIVE, SAY]]);
            let connection = ScriptedConnection::new(vec![
                build_status_then_player_say(),
                build_reply("status", &[STATUS]),
                build_reply("perceive", &[lost, VIEW]),
            ]);
            let command_id = "perceive".to_string();
            let result = run(Arc::clone(&model), Arc::clone(&connection), |_| {}).await;
            assert_eq!(result, Err(Error::Unanswered { command_id }), "{lost}");
            assert_eq!(connection.list_command_ids(), ["perceive"], "{lost}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_that_closes_before_its_reply_stops_the_agent_without_an_error() {
        let model = ScriptedModel::new(vec![vec![PERCEIVE]]);
        let connection = ScriptedConnection::new(vec![
            build_status_then_player_say(),
            build_reply("status", &[STATUS]),
            build_reply("perceive", &[CLOSED, VIEW]),
        ]);
        assert_eq!(run(model, connection, |_| {}).await, Ok(()));
    }

    /// A model whose reply never comes.
    struct SilentModel;

    impl Model for SilentModel {
        async fn request_tool_calls(
            &self,
            _messages: &[model::Message],
        ) -> Result<Vec<ToolCall>, CompletionError> {
            std::future::pending().await
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_that_never_replies_stops_the_agent() {
        let connection = ScriptedConnection::new(vec![
            build_status_then_player_say(),
            build_reply("status", &[STATUS]),
        ]);
        assert_eq!(
            run(SilentModel, connection, |_| {}).await,
            Err(Error::ModelTimedOut)
        );
    }
}
