//! One GM turn: it handles one turn cause, may span several model calls, and is not a Spookery
//! round.

use std::future::Future;
use std::time::Duration;

use tracing::Instrument;

use crate::model;
use crate::observation;
use crate::tool;
use crate::{Agent, Connection, Error, Model, ToolCall};

/// The most model calls one turn makes. It stops a model that never ends its turn.
const MAX_MODEL_CALLS: usize = 20;

/// The longest one step of a turn may take: a model call, a tool call or the commit that ends
/// the turn.
const STEP_TIMEOUT: Duration = Duration::from_secs(300);

/// Runs one turn to its end. `cause` started it, and `conversation` holds its opening messages.
/// The `gm_turn` span around it holds the turn's model calls and records their count, even for a
/// turn that fails.
pub(crate) async fn run<M: Model, Conn: Connection>(
    agent: &Agent<M, Conn>,
    conversation: Vec<model::Message>,
    cause: observation::TurnCause,
) -> Result<(), Error> {
    let span = tracing::info_span!(
        "gm_turn",
        spookery.role = "gm",
        spookery.turn_cause = ?cause,
        spookery.world_time = agent.state().world_time_ticks,
        spookery.model_call_count = tracing::field::Empty,
    );
    async {
        let start = std::time::Instant::now();
        let mut model_call_count = 0;
        let result = run_steps(agent, conversation, &mut model_call_count).await;
        span.record("spookery.model_call_count", model_call_count);
        result?;
        tracing::info!(elapsed_ms = start.elapsed().as_millis(), "GM turn ended");
        Ok(())
    }
    .instrument(span.clone())
    .await
}

/// Calls the model and answers each of its tool calls in order until it is done. Then, unless
/// the turn already committed, commits if the round waits for no one.
async fn run_steps<M: Model, Conn: Connection>(
    agent: &Agent<M, Conn>,
    mut conversation: Vec<model::Message>,
    model_call_count: &mut usize,
) -> Result<(), Error> {
    loop {
        let tool_calls = request_tool_calls(agent, &conversation, model_call_count).await?;
        if tool_calls.is_empty() {
            break;
        }
        conversation.push(model::Message::Assistant {
            tool_calls: tool_calls.clone(),
        });
        for tool_call in tool_calls {
            let content = run_with_timeout(agent, tool::handle(agent, &tool_call)).await?;
            conversation.push(model::Message::Tool {
                tool_call_id: tool_call.id,
                content,
            });
        }
    }
    let is_committed = agent.state().is_committed_this_turn;
    if !is_committed {
        run_with_timeout(agent, agent.commit_if_ready()).await?;
    }
    Ok(())
}

/// The model's next tool calls, or an empty list when it is done, its call failed or the turn
/// reached `MAX_MODEL_CALLS`. The last two are reported.
async fn request_tool_calls<M: Model, Conn: Connection>(
    agent: &Agent<M, Conn>,
    conversation: &[model::Message],
    model_call_count: &mut usize,
) -> Result<Vec<ToolCall>, Error> {
    if *model_call_count >= MAX_MODEL_CALLS {
        (agent.report)(&format!(
            "model call limit: the GM turn stopped after {MAX_MODEL_CALLS} model calls"
        ));
        return Ok(Vec::new());
    }
    *model_call_count += 1;
    let model_call = async { Ok(agent.model.request_tool_calls(conversation).await) };
    Ok(run_with_timeout(agent, model_call)
        .await?
        .unwrap_or_else(|err| {
            (agent.report)(&err.to_string());
            Vec::new()
        }))
}

/// Runs `step` for at most `STEP_TIMEOUT`. A step that runs out of time fails with
/// `Error::Unanswered` when a command is in flight, and otherwise with `Error::ModelTimedOut`,
/// since only a model call sends no command.
async fn run_with_timeout<M: Model, Conn: Connection, T>(
    agent: &Agent<M, Conn>,
    step: impl Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    match tokio::time::timeout(STEP_TIMEOUT, step).await {
        Ok(result) => result,
        Err(_) => Err(match agent.command_id_in_flight().take() {
            Some(command_id) => {
                tracing::debug!(command_id, "the reply did not come in time");
                Error::Unanswered { command_id }
            }
            None => Error::ModelTimedOut,
        }),
    }
}
