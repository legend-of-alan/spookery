//! One GM turn and the graph that plays it: `model_call` for tool calls, `tool_result` for
//! each one, and `turn_end`. The graph owns every transition inside a turn; its context
//! holds only what the edges read.

use std::sync::Arc;

use graph_flow::{Graph, GraphBuilder, Session};
use tracing::Instrument;

use crate::context::TurnCause;
use crate::model;
use crate::task;
use crate::{Agent, Connection, Model, ToolCall};

/// The most model calls one turn makes. It stops a model that never ends its turn.
pub(crate) const MAX_MODEL_CALLS: usize = 20;

/// The graph's nodes.
pub(crate) const MODEL_CALL: &str = "model_call";
pub(crate) const TOOL_RESULT: &str = "tool_result";
pub(crate) const TURN_END: &str = "turn_end";

/// How many model calls this turn made.
pub(crate) const MODEL_CALL_COUNT: &str = "model_call_count";
/// Set when the model is done, its call failed or the turn reached `MAX_MODEL_CALLS`.
pub(crate) const DONE: &str = "done";

/// One GM turn: it handles one turn cause, may span several model calls, and is not a Spookery round.
#[derive(Default)]
pub(crate) struct Turn {
    pub(crate) conversation: Vec<model::Message>,
    /// The world time the client last read when the turn started.
    pub(crate) world_time: u64,
}

impl Turn {
    /// The first call of the model's last reply that has no tool result yet. Each call's
    /// result follows its reply in order, so the results after the reply count the calls run.
    pub(crate) fn next_call(&self) -> Option<ToolCall> {
        self.conversation
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, message)| match message {
                model::Message::Assistant { tool_calls } => {
                    let results_after = self.conversation.len() - i - 1;
                    Some(tool_calls.get(results_after).cloned())
                }
                _ => None,
            })
            .flatten()
    }
}

fn is_done(context: &graph_flow::Context) -> bool {
    context.get(DONE).unwrap_or_default()
}

/// Built once per `run`.
pub(crate) fn build_graph<M: Model, Conn: Connection>(agent: &Arc<Agent<M, Conn>>) -> Graph {
    GraphBuilder::new("gm_turn")
        .add_task(Arc::new(task::ModelCall(Arc::clone(agent))))
        .add_task(Arc::new(task::ToolResult(Arc::clone(agent))))
        .add_task(Arc::new(task::TurnEnd(Arc::clone(agent))))
        .add_conditional_edge(MODEL_CALL, is_done, TURN_END, TOOL_RESULT)
        .add_conditional_edge(
            TOOL_RESULT,
            {
                let agent = Arc::clone(agent);
                move |_: &graph_flow::Context| agent.turn().next_call().is_some()
            },
            TOOL_RESULT,
            MODEL_CALL,
        )
        .build()
        .expect("turn graph")
}

/// Plays `turn`, which `cause` started, through `graph` to its end, inside a `gm_turn` span
/// that holds the turn's model calls.
pub(crate) async fn play<M: Model, Conn: Connection>(
    graph: &Graph,
    agent: &Agent<M, Conn>,
    turn: Turn,
    cause: TurnCause,
) -> graph_flow::Result<()> {
    let span = tracing::info_span!(
        "gm_turn",
        spookery.role = "gm",
        spookery.turn_cause = ?cause,
        spookery.world_time = turn.world_time,
        spookery.model_call_count = tracing::field::Empty,
    );
    async {
        let started = std::time::Instant::now();
        *agent.turn() = turn;
        let mut session = Session::new_from_task(String::new(), MODEL_CALL);
        graph.execute_session(&mut session).await?;
        let model_call_count: usize = session.context.get(MODEL_CALL_COUNT).unwrap_or_default();
        span.record("spookery.model_call_count", model_call_count);
        tracing::info!(elapsed_ms = started.elapsed().as_millis(), "GM turn ended");
        Ok(())
    }
    .instrument(span.clone())
    .await
}
