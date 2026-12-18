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
    /// How many replies were ever scripted.
    scripted: usize,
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
        script.scripted += 1;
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
    /// scripted reply has asked again, and was told it is done.
    pub async fn wait_past_script(&self) -> Vec<Vec<model::Message>> {
        wait::until("a model call past the script", async || {
            let script = self.script.lock().unwrap();
            if script.calls.len() > script.scripted {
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
}

/// Starts the AI GM with `model` and returns once it has written `listening`.
pub(crate) async fn start_ai_gm(world: &World, model: impl Model) -> AiGm {
    let addr: SocketAddr = host::read_game_addr(world).parse().unwrap();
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
    host::find_live_mut(world).process.take();
    let _ = gm.thread.join();
}
