//! A scripted model and the AI GM that runs on it, run in this process on a paused clock.

use std::collections::VecDeque;
use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use spookery::agent::{model, CompletionError, Model, ToolCall};
use spookery::ai_gm;
use spookery_model::chat_completions;

use crate::support;
use crate::World;

use super::host::{self, wait};

/// How long a paused model call waits on the AI GM's paused clock.
pub(crate) const HOLD: Duration = Duration::from_secs(1);

/// How far `AiGm::advance_until` moves the AI GM's paused clock between two checks.
const CLOCK_STEP: Duration = Duration::from_millis(100);

/// A model that answers each call with the next scripted tool calls, read through
/// `chat_completions::parse_reply` the way `HttpModel` reads a reply. With no script left it answers with
/// its `repeat` calls, none unless set.
#[derive(Clone, Default)]
pub struct ScriptedModel {
    script: Arc<Mutex<Script>>,
}

#[derive(Default)]
struct Script {
    replies: VecDeque<Result<String, CompletionError>>,
    /// How many calls were made since the script ran out.
    calls_past_script: usize,
    /// The reply once the script runs out, none for a reply with no calls.
    repeat: Option<String>,
    /// How many of the next calls wait `HOLD` before they answer.
    pause_count: usize,
    calls: Vec<Vec<model::Message>>,
}

impl ScriptedModel {
    /// One reply that makes `calls`, each a tool name and its arguments. No calls is done.
    pub fn push(&self, calls: &[(&str, &str)]) {
        self.push_reply(Ok(render_completion(calls)));
    }

    pub fn push_error(&self, err: CompletionError) {
        self.push_reply(Err(err));
    }

    fn push_reply(&self, reply: Result<String, CompletionError>) {
        let mut script = self.script.lock().unwrap();
        script.replies.push_back(reply);
        script.calls_past_script = 0;
    }

    /// The calls every reply makes once the script runs out.
    pub fn repeat(&self, calls: &[(&str, &str)]) {
        self.script.lock().unwrap().repeat = Some(render_completion(calls));
    }

    pub fn hold_next(&self) {
        self.script.lock().unwrap().pause_count += 1;
    }

    /// The messages of each call so far.
    pub fn calls(&self) -> Vec<Vec<model::Message>> {
        self.script.lock().unwrap().calls.clone()
    }

    /// Waits until the model was called once past its script: the turn that read the last
    /// scripted reply has asked again, and was told it is done. `gm` runs on this model.
    pub(crate) async fn wait_past_script(&self, gm: &AiGm) -> Vec<Vec<model::Message>> {
        gm.advance_until("a model call past the script", async || {
            let script = self.script.lock().unwrap();
            if script.calls_past_script > 0 {
                Ok(script.calls.clone())
            } else {
                Err(script.calls.len())
            }
        })
        .await
    }
}

impl Model for ScriptedModel {
    async fn request_tool_calls(
        &self,
        messages: &[model::Message],
    ) -> Result<Vec<ToolCall>, CompletionError> {
        let (reply, paused) = {
            let mut script = self.script.lock().unwrap();
            script.calls.push(messages.to_vec());
            if script.replies.is_empty() {
                script.calls_past_script += 1;
            }
            let paused = script.pause_count > 0;
            script.pause_count = script.pause_count.saturating_sub(1);
            let repeat = script
                .repeat
                .clone()
                .unwrap_or_else(|| render_completion(&[]));
            (script.replies.pop_front().unwrap_or(Ok(repeat)), paused)
        };
        if paused {
            tokio::time::sleep(HOLD).await;
        }
        chat_completions::parse_reply(&reply?).map(|reply| reply.tool_calls)
    }
}

/// A chat-completions reply that makes `calls`, each a tool id and its arguments.
pub(crate) fn render_completion(calls: &[(&str, &str)]) -> String {
    let calls: Vec<Value> = calls
        .iter()
        .enumerate()
        .map(|(index, (tool_id, arguments))| {
            json!({
                "id": format!("call_{index}"),
                "type": "function",
                "function": { "name": tool_id, "arguments": arguments }
            })
        })
        .collect();
    json!({
        "id": "stub",
        "object": "chat.completion",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": "prose", "tool_calls": calls }
        }],
        "usage": { "prompt_tokens": 120, "completion_tokens": 7 }
    })
    .to_string()
}

/// The tool results a model call carried, in order, each beside the id of the tool it answers.
pub(crate) fn read_tool_results(messages: &[model::Message]) -> Vec<(String, String)> {
    let mut tool_ids = Vec::new();
    let mut results = Vec::new();
    for message in messages {
        match message {
            model::Message::Assistant { tool_calls } => {
                tool_ids = (tool_calls.iter().rev())
                    .map(|tool_call| tool_call.tool_id.clone())
                    .collect();
            }
            model::Message::Tool { content, .. } => {
                let tool_id = tool_ids.pop().expect("a tool call for each result");
                results.push((tool_id, content.clone()));
            }
            _ => {}
        }
    }
    results
}

/// What the HTTP model stub has seen: each request in order, and how many of their
/// connections the client has closed.
#[derive(Default)]
pub(crate) struct StubLog {
    pub(crate) posts: Vec<String>,
    pub(crate) close_count: usize,
}

/// `ai_gm::run` on its own thread, on a current-thread runtime whose clock starts paused.
/// A blocking task that stays open for the run keeps tokio from auto-advancing, so paused time moves
/// only on `advance`.
pub struct AiGm {
    /// What the run wrote to `err`, and then its error if it returned one, as `spook ai-gm`
    /// prints it.
    pub err: Arc<Mutex<String>>,
    advance: tokio::sync::mpsc::UnboundedSender<host::Advance>,
    pub thread: thread::JoinHandle<Result<(), spookery::agent::Error>>,
}

impl AiGm {
    /// Moves the AI GM's paused clock forward, after the AI GM has read what was ready for
    /// it. Timers due by then have fired when this returns.
    pub async fn advance(&self, by: Duration) {
        let ended = || panic!("the AI GM ended\n{}", support::read_text(&self.err));
        let (ack, acked) = tokio::sync::oneshot::channel();
        self.advance.send((by, ack)).unwrap_or_else(|_| ended());
        support::expect_within_limit("the AI GM's clock advance", acked)
            .await
            .unwrap_or_else(|_| ended());
    }

    /// `wait::until`, moving the AI GM's paused clock on by `CLOCK_STEP` after each failed check, so
    /// that a turn waiting out `SETTLE` starts.
    pub(crate) async fn advance_until<T, Seen: std::fmt::Display>(
        &self,
        label: &str,
        mut check: impl AsyncFnMut() -> Result<T, Seen>,
    ) -> T {
        wait::until(label, async || {
            let checked = check().await;
            if checked.is_err() {
                self.advance(CLOCK_STEP).await;
            }
            checked
        })
        .await
    }
}

/// The scenario's AI GM, which has started.
pub(crate) fn find_ai_gm(world: &World) -> &AiGm {
    world.ai_gm.as_ref().expect("the AI GM runs")
}

/// Starts the AI GM with `model` and returns once it has written `listening`.
pub(crate) async fn start_ai_gm(world: &World, model: impl Model) -> AiGm {
    let addr: SocketAddr = host::read_game_addr(world).parse().unwrap();
    start_ai_gm_at(addr, model).await
}

/// Starts the AI GM on the game port at `addr` with `model`, and returns once it has written
/// `listening`.
pub(crate) async fn start_ai_gm_at(addr: SocketAddr, model: impl Model) -> AiGm {
    let (read, mut write) = std::io::pipe().unwrap_or_else(|err| panic!("pipe: {err}"));
    let err = Arc::new(Mutex::new(String::new()));
    support::drain(read, Arc::clone(&err));
    let (advance, mut advances) = tokio::sync::mpsc::unbounded_channel::<host::Advance>();
    let thread = thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap_or_else(|err| panic!("runtime: {err}"));
        let report = write
            .try_clone()
            .unwrap_or_else(|err| panic!("pipe: {err}"));
        let result = runtime.block_on(async {
            let (_tx, rx) = std::sync::mpsc::channel::<()>();
            tokio::task::spawn_blocking(move || rx.recv());
            let gm = ai_gm::run(addr, model, report);
            tokio::pin!(gm);
            loop {
                tokio::select! {
                    biased;
                    result = &mut gm => break result,
                    Some((by, ack)) = advances.recv() => {
                        tokio::time::advance(by).await;
                        let _ = ack.send(());
                    }
                }
            }
        });
        if let Err(err) = &result {
            let _ = writeln!(write, "{err}");
        }
        result
    });
    let gm = AiGm {
        err,
        advance,
        thread,
    };
    wait::text_after(&gm.err, 0, "listening").await;
    gm
}

/// Stops the host, which closes the AI GM's connection, and waits for the AI GM to end.
pub(crate) fn stop_ai_gm(world: &mut World, gm: AiGm) {
    let live = host::find_live_mut(world);
    live.process.take();
    live.in_process.take();
    let _ = gm.thread.join();
}

/// A TCP proxy between the AI GM and the game port whose connections a step can drop. It
/// forwards each connection opened through it to the game port.
pub struct DroppingProxy {
    pub addr: SocketAddr,
    open_connections: Arc<Mutex<Vec<ProxiedConnection>>>,
    /// Whether a new connection waits before it is forwarded to the game port.
    holding_tx: tokio::sync::watch::Sender<bool>,
}

/// One connection open through a `DroppingProxy`.
struct ProxiedConnection {
    /// Drops the connection.
    drop_tx: tokio::sync::oneshot::Sender<()>,
    /// Hears once both of its sides are closed.
    closed_rx: tokio::sync::oneshot::Receiver<()>,
}

impl DroppingProxy {
    /// Listens on a free loopback port and forwards each connection to `game_addr`.
    pub(crate) async fn open(game_addr: SocketAddr) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|err| panic!("bind the proxy: {err}"));
        let addr = listener
            .local_addr()
            .unwrap_or_else(|err| panic!("proxy address: {err}"));
        let open_connections = Arc::new(Mutex::new(Vec::new()));
        let accepted_connections = Arc::clone(&open_connections);
        let (holding_tx, holding_rx) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let (drop_tx, drop_rx) = tokio::sync::oneshot::channel();
                let (closed_tx, closed_rx) = tokio::sync::oneshot::channel();
                accepted_connections
                    .lock()
                    .unwrap()
                    .push(ProxiedConnection { drop_tx, closed_rx });
                let mut holding_rx = holding_rx.clone();
                tokio::spawn(async move {
                    let _ = holding_rx.wait_for(|is_holding| !is_holding).await;
                    forward(client, game_addr, drop_rx, closed_tx).await;
                });
            }
        });
        Self {
            addr,
            open_connections,
            holding_tx,
        }
    }

    /// Makes each connection opened from now on wait, until `release_new_connections`.
    pub(crate) fn hold_new_connections(&self) {
        self.holding_tx.send_replace(true);
    }

    /// Lets the connections `hold_new_connections` kept waiting reach the game port.
    pub(crate) fn release_new_connections(&self) {
        self.holding_tx.send_replace(false);
    }

    /// Drops every connection open through the proxy: the game port's side first, then the
    /// client's once the host has let go of its connection and closed it.
    pub(crate) async fn drop_connections(&self) {
        let open_connections = std::mem::take(&mut *self.open_connections.lock().unwrap());
        for ProxiedConnection { drop_tx, closed_rx } in open_connections {
            let _ = drop_tx.send(());
            let _ = support::expect_within_limit("a proxy connection to close", closed_rx).await;
        }
    }
}

/// Copies bytes both ways between `client` and a new connection to `game_addr` until either
/// side closes or `drop_rx` fires, then closes the game port's side, waits for the host to close
/// it, and closes the client's. `closed_tx` hears once both are closed.
async fn forward(
    client: tokio::net::TcpStream,
    game_addr: SocketAddr,
    drop_rx: tokio::sync::oneshot::Receiver<()>,
    closed_tx: tokio::sync::oneshot::Sender<()>,
) {
    use tokio::io::AsyncWriteExt;

    let Ok(game) = tokio::net::TcpStream::connect(game_addr).await else {
        return;
    };
    let (mut client_read, mut client_write) = client.into_split();
    let (mut game_read, mut game_write) = game.into_split();
    let to_client = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut game_read, &mut client_write).await;
        let _ = client_write.shutdown().await;
    });
    tokio::select! {
        _ = tokio::io::copy(&mut client_read, &mut game_write) => {}
        _ = drop_rx => {}
    }
    let _ = game_write.shutdown().await;
    let _ = to_client.await;
    drop(client_read);
    let _ = closed_tx.send(());
}
