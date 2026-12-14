//! One trial: a case played once, on a fresh copy of its pack, through the model GM.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::json;
use spookery_agent::{connection, model, CompletionError, Model, ToolCall};
use spookery_client_net::ws;
use spookery_model::http_model::HttpModel;
use spookery_protocol::{Addrs, ClientMessage, HostMessage, HostPayload};
use tokio::sync::{oneshot, watch, Notify};
use tracing::Instrument;

use crate::case::Case;

/// What one trial left: how it ended, and the GM connection's lines.
pub(crate) struct Trial {
    pub(crate) outcome: Outcome,
    /// Each message the GM's connection sent or read, one JSON line each in the
    /// `crates/protocol/sessions/v14.jsonl` shape.
    pub(crate) transcript: Vec<String>,
}

/// How a trial ended, as `result.json` holds it. Display is its `outcome` word.
#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    /// The GM ended the case's GM turns.
    Done,
    /// The timeout passed first.
    TimedOut,
    /// `spookery_agent::run` stopped with this error before the trial ended.
    AgentFailed { error: String },
}

impl Outcome {
    fn as_str(&self) -> &'static str {
        match self {
            Outcome::Done => "done",
            Outcome::TimedOut => "timed_out",
            Outcome::AgentFailed { .. } => "agent_failed",
        }
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Plays `case` once through `model` inside an `eval_trial` span, and removes the pack copy
/// after. An error is a problem with the case or the harness, not with the GM.
pub(crate) async fn play(
    case: &Case,
    trial_index: u32,
    model: &Arc<HttpModel>,
    timeout: Duration,
) -> Result<Trial, String> {
    let span = tracing::info_span!(
        "eval_trial",
        spookery.trial_index = trial_index,
        spookery.outcome = tracing::field::Empty,
    );
    let trial = play_on_copy(case, model, timeout)
        .instrument(span.clone())
        .await?;
    span.record("spookery.outcome", trial.outcome.as_str());
    Ok(trial)
}

async fn play_on_copy(
    case: &Case,
    model: &Arc<HttpModel>,
    timeout: Duration,
) -> Result<Trial, String> {
    let pack_dir = create_temp_dir(&case.id)?;
    let played = match copy_dir(&case.pack_dir, &pack_dir) {
        Ok(()) => play_hosted(case, &pack_dir, model, timeout).await,
        Err(err) => Err(err),
    };
    let removed =
        fs::remove_dir_all(&pack_dir).map_err(|err| format!("{}: {err}", pack_dir.display()));
    let trial = played?;
    removed?;
    Ok(trial)
}

/// A new empty folder under the temp dir for one trial's pack copy.
fn create_temp_dir(case_id: &str) -> Result<PathBuf, String> {
    let nanos = (SystemTime::now().duration_since(UNIX_EPOCH))
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "spook-agent-eval-{case_id}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    Ok(dir)
}

/// Copies every file under `from` into `to`, which exists.
fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    let fail = |path: &Path, err: io::Error| format!("{}: {err}", path.display());
    for entry in fs::read_dir(from).map_err(|err| fail(from, err))? {
        let entry = entry.map_err(|err| fail(from, err))?;
        let (source, dest) = (entry.path(), to.join(entry.file_name()));
        if entry
            .file_type()
            .map_err(|err| fail(&source, err))?
            .is_dir()
        {
            fs::create_dir(&dest).map_err(|err| fail(&dest, err))?;
            copy_dir(&source, &dest)?;
        } else {
            fs::copy(&source, &dest).map_err(|err| fail(&source, err))?;
        }
    }
    Ok(())
}

/// Hosts the pack at `pack_dir` in this process on port 0, plays the trial against it, then
/// stops the host and waits for it to let the pack go.
async fn play_hosted(
    case: &Case,
    pack_dir: &Path,
    model: &Arc<HttpModel>,
    timeout: Duration,
) -> Result<Trial, String> {
    let lock = spookery_engine::lock::take(pack_dir).map_err(|err| err.to_string())?;
    let session =
        spookery_engine::startup::resume(pack_dir, lock).map_err(|err| err.to_string())?;
    let (addrs_reader, addrs_writer) = io::pipe().map_err(|err| err.to_string())?;
    let mut config = spookery_host::Config::new(SocketAddr::from(([127, 0, 0, 1], 0)));
    config.out = Box::new(addrs_writer);
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let host = tokio::spawn(spookery_host::serve(session, config, async {
        let _ = stop_rx.await;
    }));
    let played = match read_game_addr(addrs_reader).await {
        Ok(addr) => play_with_gm(case, addr, model, timeout).await,
        Err(err) => Err(err),
    };
    let _ = stop_tx.send(());
    let served = match host.await {
        Ok(served) => served.map_err(|err| err.to_string()),
        Err(err) => Err(err.to_string()),
    };
    served?;
    played
}

/// The game port from the host's `listening` line on `reader`. The rest of the host console
/// is read and dropped until the host ends.
async fn read_game_addr(reader: io::PipeReader) -> Result<SocketAddr, String> {
    let (line_tx, line_rx) = oneshot::channel();
    tokio::task::spawn_blocking(move || {
        let mut reader = BufReader::new(reader);
        let mut line = String::new();
        let _ = line_tx.send(reader.read_line(&mut line).map(|_| line));
        let _ = io::copy(&mut reader, &mut io::sink());
    });
    let not_listening = || "the host stopped before it listened".to_string();
    let line = (line_rx.await)
        .map_err(|_| not_listening())?
        .map_err(|err| err.to_string())?;
    let addrs: Addrs = serde_json::from_str(&line).map_err(|_| not_listening())?;
    addrs.game.parse().map_err(|_| not_listening())
}

/// Connects the agent as the GM on `addr`, sends the players' lines once it listens, and waits
/// for the case's GM turns to end or for `timeout`. The agent is dropped, not awaited.
async fn play_with_gm(
    case: &Case,
    addr: SocketAddr,
    model: &Arc<HttpModel>,
    timeout: Duration,
) -> Result<Trial, String> {
    let (connection, hello) = (ws::Connection::open(addr, "gm").await)
        .map_err(|err| format!("the GM could not connect: {err}"))?;
    let transcript = Arc::new(Mutex::new(Vec::new()));
    let turn_ends = Arc::new(TurnEnds::default());
    let gm_connection = GmConnection {
        connection: tokio::sync::Mutex::new(connection),
        transcript: Arc::clone(&transcript),
        awaiting_reply_id: Mutex::default(),
        turn_ends: Arc::clone(&turn_ends),
    };
    gm_connection.record("get", &hello);
    let turn_counter = TurnCounter {
        model: Arc::clone(model),
        turn_ends: Arc::clone(&turn_ends),
    };
    let listening = Arc::new(Notify::new());
    let report = {
        let listening = Arc::clone(&listening);
        move |line: &str| {
            if line == "listening" {
                listening.notify_one();
            }
        }
    };
    let mut ended_turn_count = turn_ends.count.subscribe();
    let players = async {
        listening.notified().await;
        let _connections = send_player_lines(case, addr).await?;
        (ended_turn_count
            .wait_for(|count| *count >= case.gm_turns.get())
            .await)
            .map_err(|_| "the GM's connection closed".to_string())?;
        Ok::<(), String>(())
    };
    let outcome = tokio::select! {
        ran = spookery_agent::run(turn_counter, gm_connection, report) => Outcome::AgentFailed {
            error: match ran {
                Err(err) => err.to_string(),
                Ok(()) => "the host closed the GM's connection".to_string(),
            },
        },
        played = players => {
            played?;
            Outcome::Done
        }
        () = tokio::time::sleep(timeout) => Outcome::TimedOut,
    };
    let transcript = std::mem::take(&mut *transcript.lock().expect("transcript"));
    Ok(Trial {
        outcome,
        transcript,
    })
}

/// Sends each of the case's player lines on its PC's connection, opened at its first line,
/// and reads until the line's reply before the next. Returns the open connections, keyed by
/// actor id. A refused line is an error naming `seats.jsonl`, its line and the refusal code.
async fn send_player_lines(
    case: &Case,
    addr: SocketAddr,
) -> Result<HashMap<String, ws::Connection>, String> {
    let mut connections = HashMap::new();
    for player_line in &case.player_lines {
        let fail = |detail: String| {
            format!(
                "{}: line {}: {detail}",
                case.seats_path.display(),
                player_line.line_number
            )
        };
        if !connections.contains_key(&player_line.actor_id) {
            let (connection, _hello) = (ws::Connection::open(addr, "player").await)
                .map_err(|err| fail(err.to_string()))?;
            connections.insert(player_line.actor_id.clone(), connection);
        }
        let connection = (connections.get_mut(&player_line.actor_id)).expect("opened above");
        (connection.send_message(&player_line.message).await)
            .map_err(|err| fail(err.to_string()))?;
        loop {
            let message = (connection.recv().await)
                .ok_or_else(|| fail("the host closed the connection".to_string()))?
                .map_err(|err| fail(err.to_string()))?;
            if message.reply_to.as_deref() != Some(player_line.message_id.as_str()) {
                continue;
            }
            if let HostPayload::Refused(refusal) = message.payload {
                return Err(fail(format!(
                    "the host refused it [{}]",
                    refusal.code.as_str()
                )));
            }
            break;
        }
    }
    Ok(connections)
}

/// The GM turns that ended, shared by the model the agent calls and the GM's connection. A
/// model reply with no tool calls, or a failed call, ends the turn, and the turn has ended
/// once the agent next reads with no command in flight, after any commit the turn ends with.
struct TurnEnds {
    /// Set when the last model reply ended the turn.
    is_ending: AtomicBool,
    /// How many turns have ended.
    count: watch::Sender<u32>,
}

impl Default for TurnEnds {
    fn default() -> Self {
        Self {
            is_ending: AtomicBool::new(false),
            count: watch::Sender::new(0),
        }
    }
}

/// The model the agent calls: `HttpModel`, noting each reply that ends the turn.
struct TurnCounter {
    model: Arc<HttpModel>,
    turn_ends: Arc<TurnEnds>,
}

impl Model for TurnCounter {
    async fn request_tool_calls(
        &self,
        messages: &[model::Message],
    ) -> Result<Vec<ToolCall>, CompletionError> {
        let reply = self.model.request_tool_calls(messages).await;
        let is_ending = reply.as_ref().map_or(true, Vec::is_empty);
        self.turn_ends.is_ending.store(is_ending, Ordering::Relaxed);
        reply
    }
}

/// The GM's connection, shared by `&self` one call at a time. It keeps each message it sends
/// and reads in the transcript, and counts a turn as ended at the first read after a turn's
/// last model reply that awaits no reply.
struct GmConnection {
    connection: tokio::sync::Mutex<ws::Connection>,
    transcript: Arc<Mutex<Vec<String>>>,
    /// The id of the message sent last, until its reply is read.
    awaiting_reply_id: Mutex<Option<String>>,
    turn_ends: Arc<TurnEnds>,
}

impl GmConnection {
    /// Appends `message` to the transcript under `direction`, `send` or `get`.
    fn record(&self, direction: &str, message: &impl Serialize) {
        let line = json!({"connection": "gm", direction: message}).to_string();
        self.transcript.lock().expect("transcript").push(line);
    }

    fn lock_awaiting_reply_id(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.awaiting_reply_id.lock().expect("awaiting reply id")
    }
}

impl spookery_agent::Connection for GmConnection {
    async fn send(&self, message: ClientMessage) -> Result<(), connection::Error> {
        self.record("send", &message);
        self.lock_awaiting_reply_id().clone_from(&message.id);
        let mut connection = self.connection.lock().await;
        (connection.send_message(&message).await).map_err(to_connection_error)
    }

    async fn recv(&self) -> Option<Result<HostMessage, connection::Error>> {
        let is_idle = self.lock_awaiting_reply_id().is_none();
        if is_idle && self.turn_ends.is_ending.swap(false, Ordering::Relaxed) {
            self.turn_ends.count.send_modify(|count| *count += 1);
        }
        let mut connection = self.connection.lock().await;
        let message = match connection.recv().await? {
            Ok(message) => message,
            Err(err) => return Some(Err(to_connection_error(err))),
        };
        self.record("get", &message);
        let mut awaiting_reply_id = self.lock_awaiting_reply_id();
        if message.reply_to.is_some() && message.reply_to == *awaiting_reply_id {
            awaiting_reply_id.take();
        }
        Some(Ok(message))
    }
}

/// The agent's `connection::Error` for a failed connection.
fn to_connection_error(err: ws::Error) -> connection::Error {
    connection::Error(err.to_string())
}
