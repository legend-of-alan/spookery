//! The Spookery AI GM. `run` connects as the GM and runs each turn through a graph that
//! awaits two adapters the client implements: a `Model` and a `Connection`. It reads the
//! host's one ordered stream and decides from everything up to the last `seq` it read.

pub mod connection;
mod context;
pub mod model;
mod observation;
mod task;
pub mod tool;
mod turn;

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use graph_flow::GraphError;
use serde_json::{json, Value};
use spookery_protocol as protocol;

pub use crate::connection::Connection;
use crate::context::ClientState;
pub use crate::model::{CompletionError, Model, ToolCall};
use crate::protocol::{ClientMessage, CommitArgs, HostPayload, Refusal};
pub use crate::tool::TOOLS;
use crate::turn::Turn;

/// Why `run` stopped before the host closed the connection. Display is the line the client prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The host refused the agent's first `status`. Display is the refusal as JSON.
    Refused(Refusal),
    /// The `status` reply was some other payload.
    Unexpected,
    /// The connection could not be opened, or failed between turns.
    Connection(connection::Error),
    /// `command` was sent and its reply never read, so the host may have applied it.
    Unanswered { command: String },
    /// The turn graph stopped with no command in flight.
    Graph(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(refusal) => {
                f.write_str(&serde_json::to_string(refusal).map_err(|_| fmt::Error)?)
            }
            Error::Unexpected => f.write_str("unexpected status reply"),
            Error::Connection(err) => err.fmt(f),
            Error::Unanswered { command } => write!(
                f,
                "no reply was read to {command}, so the host may have applied it; restart spook ai-gm to read the host's state again"
            ),
            Error::Graph(detail) => write!(f, "the GM turn stopped: {detail}"),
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
    let agent = Arc::new(Agent {
        model,
        connection,
        report: Box::new(report),
        state: Mutex::default(),
        turn: Mutex::default(),
        last_id: AtomicU64::new(0),
        in_flight: Mutex::new(None),
        closed: AtomicBool::new(false),
    });
    let graph = turn::build_graph(&agent);
    match agent.send_command("status", json!({})).await {
        Ok(HostPayload::Status(status)) => agent.state().init(*status),
        Ok(HostPayload::Refused(refusal)) => return Err(Error::Refused(refusal)),
        Ok(_) => return Err(Error::Unexpected),
        Err(err) => return agent.end_run(err),
    }
    (agent.report)("listening");
    let has_queued_verbs = !agent.state().queued_verbs.is_empty();
    if !has_queued_verbs {
        if let Err(err) = agent.commit_if_ready().await {
            return agent.end_run(err);
        }
    }
    loop {
        let is_turn_due = agent.state().is_turn_due();
        if is_turn_due {
            if let Err(err) = agent.send_command("status", json!({})).await {
                return agent.end_run(err);
            }
            let turn = agent.state().start_turn();
            if let Some((cause, turn)) = turn {
                if let Err(err) = turn::run(&graph, &agent, turn, cause).await {
                    return agent.end_run(err);
                }
            }
            continue;
        }
        let message = match agent.connection.recv().await {
            Some(Ok(message)) => message,
            Some(Err(err)) => return Err(Error::Connection(err)),
            None => return Ok(()),
        };
        agent.state().record_message(&message);
        if matches!(message.payload, HostPayload::Presence { .. }) {
            if let Err(err) = agent.commit_if_ready().await {
                return agent.end_run(err);
            }
        }
    }
}

/// The AI GM on one connection: the adapters, the client state read so far, the turn being
/// run, and the command in flight. `run` and the turn graph's tasks hold it in an `Arc`.
struct Agent<M, Conn> {
    model: M,
    connection: Conn,
    report: Box<dyn Fn(&str) + Send + Sync>,
    state: Mutex<ClientState>,
    turn: Mutex<Turn>,
    /// The number in the last message id.
    last_id: AtomicU64,
    /// The command sent whose reply has not been read.
    in_flight: Mutex<Option<String>>,
    /// Set once the host closed the connection.
    closed: AtomicBool,
}

impl<M: Model, Conn: Connection> Agent<M, Conn> {
    fn state(&self) -> MutexGuard<'_, ClientState> {
        self.state.lock().expect("client state")
    }

    fn turn(&self) -> MutexGuard<'_, Turn> {
        self.turn.lock().expect("turn")
    }

    /// Sends `command` with `args`, a JSON object, and reads until its reply. Every message on
    /// the way, the reply included, goes to the client state. A reply that can't be read is
    /// an error, and `end_run` says why.
    async fn send_command(&self, command: &str, args: Value) -> graph_flow::Result<HostPayload> {
        let id = format!("a{}", self.last_id.fetch_add(1, Ordering::Relaxed) + 1);
        let lost = || GraphError::TaskExecutionFailed(String::new());
        *self.in_flight.lock().expect("in flight") = Some(command.to_string());
        let message = ClientMessage::new(&id, command, args);
        self.connection.send(message).await.map_err(|error| {
            tracing::debug!(command_id = command, %error, "the command could not be sent");
            lost()
        })?;
        loop {
            let message = match self.connection.recv().await {
                Some(Ok(message)) => message,
                Some(Err(error)) => {
                    tracing::debug!(command_id = command, %error, "the reply could not be read");
                    return Err(lost());
                }
                None => {
                    self.closed.store(true, Ordering::Relaxed);
                    return Err(lost());
                }
            };
            self.state().record_message(&message);
            if message.reply_to.as_deref() == Some(id.as_str()) {
                self.in_flight.lock().expect("in flight").take();
                return Ok(message.payload);
            }
        }
    }

    /// Commits whatever is queued with its round, an empty queue included: the host's reply.
    async fn commit(&self) -> graph_flow::Result<HostPayload> {
        let args = json!(CommitArgs {
            include_round: true,
            session_id: None
        });
        self.send_command("commit", args).await
    }

    /// Commits once the round waits for no one: while a PC is present, reads `status`, and when
    /// its `waiting_on` is empty commits and keeps the `committed` reply for the next
    /// observation. A commit that moved the world time adds the commit turn cause, so the model
    /// narrates it. With no PC present nothing commits, and the world waits for a player.
    async fn commit_if_ready(&self) -> graph_flow::Result<()> {
        if self.state().actors_present.is_empty() {
            return Ok(());
        }
        self.send_command("status", json!({})).await?;
        if !self.state().waiting_on.is_empty() {
            return Ok(());
        }
        let world_time_ticks = self.state().world_time_ticks;
        let reply = self.commit().await?;
        let mut state = self.state();
        if let HostPayload::Committed(commit) = reply {
            state.keep_last_commit(commit);
        }
        if state.world_time_ticks != world_time_ticks {
            state.add_commit_cause();
        }
        Ok(())
    }

    /// How `run` ends once the connection or the graph stopped with `detail`: quietly when
    /// the host closed the connection, and otherwise naming the command in flight.
    fn end_run(&self, detail: impl fmt::Display) -> Result<(), Error> {
        if self.closed.load(Ordering::Relaxed) {
            return Ok(());
        }
        Err(match self.in_flight.lock().expect("in flight").take() {
            Some(command) => Error::Unanswered { command },
            None => Error::Graph(detail.to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::protocol::HostMessage;

    const STATUS: &str = r#"{"kind":"status","presence":{"players":1,"actors_present":["pc"]},"world_time":0,"round_index":0,"state_rev":1,"pack_rev":"p","last_round_at":"","queued":[],"waiting_on":["pc"],"pack":{"menu":[],"control_types":{"pc":"pc"},"places":{},"cast":{}}}"#;
    const TRUNCATED_STATUS: &str = r#"{"kind":"status","presence":{"players":1,"actors_present":["pc"]},"world_time":0,"round_index":0,"state_rev":1,"pack_rev":"p","last_round_at":"","queued":[],"waiting_on":["pc"],"pack":{"menu":[],"control_types":{"pc":"pc"},"places":{},"cast":{}},"is_missed_truncated":true}"#;
    const VIEW: &str = r#"{"kind":"view","viewer":"pc","position":{"place":"docks","name":"Docks"},"visible_actors":["pc"],"notes":[],"items":[],"habits":[]}"#;
    const ROUND: &str = r#"{"kind":"round","round_index":1,"world_time":5}"#;
    const QUEUED: &str = r#"{"kind":"queued","intent":"q2","actor":"pc","verb":"wait"}"#;
    const PLAYER_SAY: &str = r#"{"kind":"say","from":"player:pc","to":"session","text":"ok"}"#;
    const COMMITTED: &str =
        r#"{"kind":"committed","state_rev":1,"changed_keys":[],"journal_path":null,"rolls":[]}"#;
    const GM_SAY: &str = r#"{"kind":"say","from":"gm","to":"session","text":"ok"}"#;
    /// Read as a failed read rather than as a payload.
    const BROKEN: &str = "broken";
    /// Read as a read that never ends.
    const SILENT: &str = "silent";

    const PERCEIVE: (&str, &str) = ("perceive", r#"{"as":"pc"}"#);
    const SAY: (&str, &str) = ("say", r#"{"to":"session","text":"ok"}"#);

    /// What the scripted host sends for one command: `payloads`, the last of them the reply, and
    /// then `then`, which arrive while the agent waits.
    struct Answer {
        command: &'static str,
        payloads: Vec<&'static str>,
        then: Vec<&'static str>,
    }

    fn answer(command: &'static str, payloads: &[&'static str]) -> Answer {
        Answer {
            command,
            payloads: payloads.to_vec(),
            then: Vec::new(),
        }
    }

    /// The agent's first status, then a player's speech that starts a turn.
    fn status_then_player_say() -> Answer {
        Answer {
            then: vec![PLAYER_SAY],
            ..answer("status", &[STATUS])
        }
    }

    /// A status whose `waiting_on` names the PC, so the round waits and no commit follows it.
    fn answer_waiting_status() -> Answer {
        answer("status", &[STATUS])
    }

    /// A host that answers each command in the order scripted, and closes once nothing is
    /// left to read.
    #[derive(Default)]
    struct ScriptedConnection {
        answers: Mutex<VecDeque<Answer>>,
        inbox: Mutex<VecDeque<HostMessage>>,
        commands: Mutex<Vec<String>>,
        seq: AtomicU64,
    }

    impl ScriptedConnection {
        fn new(answers: Vec<Answer>) -> Arc<Self> {
            Arc::new(Self {
                answers: Mutex::new(answers.into()),
                ..Self::default()
            })
        }

        fn push(&self, payload: &str, reply_to: Option<&str>) {
            let payload = match payload {
                BROKEN | SILENT => json!({"kind": "text", "text": payload}),
                payload => serde_json::from_str(payload).unwrap(),
            };
            self.inbox.lock().unwrap().push_back(HostMessage {
                id: None,
                seq: Some(self.seq.fetch_add(1, Ordering::Relaxed) + 1),
                reply_to: reply_to.map(str::to_string),
                payload: serde_json::from_value(payload).unwrap(),
            });
        }

        /// The commands sent, but the `status` reads the agent makes on its own.
        fn commands(&self) -> Vec<String> {
            let commands = self.commands.lock().unwrap();
            (commands.iter())
                .filter(|command| *command != "status")
                .cloned()
                .collect()
        }
    }

    impl Connection for Arc<ScriptedConnection> {
        async fn send(&self, message: ClientMessage) -> Result<(), connection::Error> {
            let answer = self.answers.lock().unwrap().pop_front();
            let answer = answer.unwrap_or_else(|| panic!("unscripted {:?}", message.payload));
            assert_eq!(
                message.payload.kind, answer.command,
                "{:?}",
                message.payload
            );
            let (reply, before) = answer.payloads.split_last().unwrap();
            for payload in before {
                self.push(payload, None);
            }
            self.push(reply, message.id.as_deref());
            for payload in &answer.then {
                self.push(payload, None);
            }
            self.commands.lock().unwrap().push(message.payload.kind);
            Ok(())
        }

        async fn recv(&self) -> Option<Result<HostMessage, connection::Error>> {
            let message = self.inbox.lock().unwrap().pop_front()?;
            match &message.payload {
                HostPayload::Text { text } if text == BROKEN => {
                    Some(Err(connection::Error("reset".to_string())))
                }
                HostPayload::Text { text } if text == SILENT => std::future::pending().await,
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
            let calls = reply
                .iter()
                .enumerate()
                .map(|(index, (tool_id, arguments))| ToolCall {
                    id: format!("call_{index}"),
                    tool_id: tool_id.to_string(),
                    arguments: arguments.to_string(),
                })
                .collect();
            Ok(calls)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn every_call_in_a_reply_is_answered_before_the_next_ask() {
        let model = ScriptedModel::new(vec![vec![
            PERCEIVE,
            ("dance", "{}"),
            ("say", "[1]"),
            ("end_turn", "{}"),
        ]]);
        let connection = ScriptedConnection::new(vec![
            status_then_player_say(),
            answer_waiting_status(),
            answer_waiting_status(),
            answer("perceive", &[VIEW]),
            answer("commit", &[COMMITTED]),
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
        assert_eq!(ids, ["call_0", "call_1", "call_2", "call_3"]);
        assert!(results[0].1.contains("\"viewer\":\"pc\""), "{results:?}");
        let refused = r#"{"kind":"refused","code":"SCHEMA"}"#;
        assert_eq!([results[1].1, results[2].1], [refused, refused]);
        let committed = r#"{"kind":"committed","changed_keys":[],"rolls":[]}"#;
        assert_eq!(results[3].1, committed);
        assert_eq!(connection.commands(), ["perceive", "commit"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_round_the_agent_did_not_commit_drops_the_queued_move_cause() {
        let model = ScriptedModel::new(vec![vec![SAY]]);
        let connection = ScriptedConnection::new(vec![
            status_then_player_say(),
            answer_waiting_status(),
            answer_waiting_status(),
            answer("say", &[QUEUED, ROUND, GM_SAY]),
            answer_waiting_status(),
        ]);
        assert_eq!(
            run(Arc::clone(&model), Arc::clone(&connection), |_| {}).await,
            Ok(())
        );
        assert_eq!(model.calls().len(), 2);
        assert_eq!(connection.commands(), ["say"]);
    }

    /// A read that fails, and a read the graph's task timeout cuts off.
    #[tokio::test(start_paused = true)]
    async fn a_lost_reply_stops_the_agent_naming_the_command() {
        for lost in [BROKEN, SILENT] {
            let model = ScriptedModel::new(vec![vec![PERCEIVE, SAY]]);
            let connection = ScriptedConnection::new(vec![
                status_then_player_say(),
                answer_waiting_status(),
                answer_waiting_status(),
                answer("perceive", &[lost, VIEW]),
            ]);
            let command = "perceive".to_string();
            let result = run(Arc::clone(&model), Arc::clone(&connection), |_| {}).await;
            assert_eq!(result, Err(Error::Unanswered { command }), "{lost}");
            assert_eq!(connection.commands(), ["perceive"], "{lost}");
        }
    }

    /// No scenario can read the observation of a model GM whose catch-up was truncated, since the
    /// scripted model sees it only through this client, so this reads it from the model's call.
    #[tokio::test(start_paused = true)]
    async fn the_observation_after_a_truncated_status_says_so() {
        let model = ScriptedModel::new(vec![vec![], vec![]]);
        let connection = ScriptedConnection::new(vec![
            status_then_player_say(),
            answer("status", &[TRUNCATED_STATUS]),
            answer_waiting_status(),
            answer_waiting_status(),
        ]);
        assert_eq!(
            run(Arc::clone(&model), Arc::clone(&connection), |_| {}).await,
            Ok(())
        );
        let calls = model.calls();
        let observations: Vec<&str> = calls
            .iter()
            .map(|call| match call.last() {
                Some(model::Message::User { content }) => content.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert!(
            observations[0].contains("\"is_missed_truncated\":true"),
            "{observations:?}"
        );
    }
}
