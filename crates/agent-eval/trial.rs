//! One trial: a case played once, on a fresh copy of its pack, through the model GM.

mod gm;

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use spookery_client_net::ws;
use spookery_model::http_model::HttpModel;
use spookery_protocol::{Addrs, ClientMessage, HostMessage, HostPayload};
use tokio::sync::{oneshot, Notify};
use tokio::task::JoinSet;
use tracing::Instrument;

use crate::case::Case;

/// What one trial left: how it ended, and the GM connection's lines.
pub(crate) struct Trial {
    /// How the trial ended.
    pub(crate) outcome: Outcome,
    /// Each message the GM's connection sent or read, in order.
    pub(crate) transcript: Vec<TranscriptLine>,
}

/// One message the GM's connection sent or read.
pub(crate) enum TranscriptLine {
    /// A command the GM sent.
    Send(ClientMessage),
    /// A message the GM read.
    Get(HostMessage),
}

impl TranscriptLine {
    /// The line as JSON in the `crates/protocol/sessions/v14.jsonl` shape.
    pub(crate) fn to_json(&self) -> String {
        match self {
            TranscriptLine::Send(message) => json!({"connection": "gm", "send": message}),
            TranscriptLine::Get(message) => json!({"connection": "gm", "get": message}),
        }
        .to_string()
    }
}

/// How a trial ended, as `result.json` holds it.
pub enum Outcome {
    /// The GM ended the case's GM turns.
    Done,
    /// The timeout passed first.
    TimedOut,
    /// `spookery_agent::run` stopped with this error before the trial ended.
    AgentFailed { error: String },
}

impl Outcome {
    /// The `outcome` word `result.json` holds.
    pub fn as_str(&self) -> &'static str {
        match self {
            Outcome::Done => "done",
            Outcome::TimedOut => "timed_out",
            Outcome::AgentFailed { .. } => "agent_failed",
        }
    }
}

/// Plays `case` once through `http_model` on a copy of its pack, inside an `eval_trial` span,
/// and removes the copy after. An error is a problem with the case or the harness, not with
/// the GM.
pub(crate) async fn play(
    case: &Case,
    index: u32,
    http_model: &Arc<HttpModel>,
    timeout: Duration,
) -> Result<Trial, String> {
    let span = tracing::info_span!(
        "eval_trial",
        spookery.trial_index = index,
        spookery.outcome = tracing::field::Empty,
    );
    let pack_dir = create_temp_dir(&case.id)?;
    let trial = async {
        copy_dir(&case.pack_dir, &pack_dir)?;
        let trial = play_hosted(case, &pack_dir, http_model, timeout).await?;
        tracing::Span::current().record("spookery.outcome", trial.outcome.as_str());
        Ok::<_, String>(trial)
    }
    .instrument(span)
    .await;
    let removal =
        fs::remove_dir_all(&pack_dir).map_err(|err| format!("{}: {err}", pack_dir.display()));
    let trial = trial?;
    removal?;
    Ok(trial)
}

/// A new empty folder under the temp dir for one trial's pack copy.
fn create_temp_dir(case_id: &str) -> Result<PathBuf, String> {
    let since_epoch_nanos = (SystemTime::now().duration_since(UNIX_EPOCH))
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "spook-agent-eval-{case_id}-{}-{since_epoch_nanos}",
        std::process::id()
    ));
    fs::create_dir(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    Ok(dir)
}

/// Copies every regular file and folder under `from_dir` into `to_dir`, which exists.
fn copy_dir(from_dir: &Path, to_dir: &Path) -> Result<(), String> {
    let path_error = |file_path: &Path, err: io::Error| format!("{}: {err}", file_path.display());
    for entry in fs::read_dir(from_dir).map_err(|err| path_error(from_dir, err))? {
        let entry = entry.map_err(|err| path_error(from_dir, err))?;
        let (from_path, to_path) = (entry.path(), to_dir.join(entry.file_name()));
        if (entry
            .file_type()
            .map_err(|err| path_error(&from_path, err))?)
        .is_dir()
        {
            fs::create_dir(&to_path).map_err(|err| path_error(&to_path, err))?;
            copy_dir(&from_path, &to_path)?;
        } else {
            fs::copy(&from_path, &to_path).map_err(|err| path_error(&from_path, err))?;
        }
    }
    Ok(())
}

/// Hosts the pack at `pack_dir` in this process on port 0, plays the trial against it, then
/// stops the host and waits for it to let the pack go.
async fn play_hosted(
    case: &Case,
    pack_dir: &Path,
    http_model: &Arc<HttpModel>,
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
    let trial = async {
        let game_addr = read_game_addr(addrs_reader).await?;
        play_with_gm(case, game_addr, http_model, timeout).await
    }
    .await;
    let _ = stop_tx.send(());
    match host.await {
        Ok(host_end) => host_end.map_err(|err| err.to_string())?,
        Err(err) => return Err(err.to_string()),
    }
    trial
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

/// Connects the agent as the GM on `game_addr`, sends the players' lines once it listens, and
/// waits for the case's GM turns to end or for `timeout`. The agent is dropped, not awaited.
async fn play_with_gm(
    case: &Case,
    game_addr: SocketAddr,
    http_model: &Arc<HttpModel>,
    timeout: Duration,
) -> Result<Trial, String> {
    let turn_ends = Arc::new(gm::TurnEnds::default());
    let transcript = Arc::new(Mutex::new(Vec::new()));
    let gm_connection =
        gm::Connection::open(game_addr, Arc::clone(&transcript), Arc::clone(&turn_ends)).await?;
    let gm_model = gm::Model {
        http_model: Arc::clone(http_model),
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
    let mut ended_turn_count = turn_ends.subscribe();
    let players = async {
        listening.notified().await;
        let mut drains = JoinSet::new();
        for (_, mut connection) in send_player_lines(case, game_addr).await? {
            drains.spawn(async move { while let Some(Ok(_)) = connection.recv().await {} });
        }
        (ended_turn_count
            .wait_for(|count| *count >= case.gm_turn_count.get())
            .await)
            .expect("play_with_gm holds the turn count's sender");
        Ok::<(), String>(())
    };
    let outcome = tokio::select! {
        agent_end = spookery_agent::run(gm_model, gm_connection, report) => Outcome::AgentFailed {
            error: match agent_end {
                Err(err) => err.to_string(),
                Ok(()) => "the host closed the GM's connection".to_string(),
            },
        },
        players_end = players => {
            players_end?;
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
/// actor id, which the caller keeps reading so the host never drops a player. A refused line
/// is an error naming `seats.jsonl`, its line and the refusal code.
async fn send_player_lines(
    case: &Case,
    game_addr: SocketAddr,
) -> Result<HashMap<String, ws::Connection>, String> {
    let mut connections = HashMap::new();
    for player_line in &case.player_lines {
        let line_error = |cause: String| {
            format!(
                "{}: line {}: {cause}",
                case.seats_path.display(),
                player_line.line_number
            )
        };
        if !connections.contains_key(&player_line.actor_id) {
            let (connection, _hello) = (ws::Connection::open(game_addr, "player").await)
                .map_err(|err| line_error(err.to_string()))?;
            connections.insert(player_line.actor_id.clone(), connection);
        }
        let connection = (connections.get_mut(&player_line.actor_id)).expect("opened above");
        (connection.send_message(&player_line.message).await)
            .map_err(|err| line_error(err.to_string()))?;
        loop {
            let message = (connection.recv().await)
                .ok_or_else(|| line_error("the host closed the connection".to_string()))?
                .map_err(|err| line_error(err.to_string()))?;
            if message.reply_to != player_line.message.id {
                continue;
            }
            if let HostPayload::Refused(refusal) = message.payload {
                return Err(line_error(format!(
                    "the host refused it [{}]",
                    refusal.code.as_str()
                )));
            }
            break;
        }
    }
    Ok(connections)
}
