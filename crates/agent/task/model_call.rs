//! The `model_call` node.

use std::sync::Arc;

use async_trait::async_trait;
use graph_flow::{NextAction, Task, TaskResult};

use crate::model;
use crate::turn::{DONE, MAX_MODEL_CALLS, MODEL_CALL, MODEL_CALL_COUNT};
use crate::{Agent, Connection, Model};

/// Asks the model for its next tool calls, or ends the turn at `MAX_MODEL_CALLS`.
pub(crate) struct ModelCall<M, Conn>(pub(crate) Arc<Agent<M, Conn>>);

#[async_trait]
impl<M: Model, Conn: Connection> Task for ModelCall<M, Conn> {
    fn id(&self) -> &str {
        MODEL_CALL
    }

    async fn run(&self, context: graph_flow::Context) -> graph_flow::Result<TaskResult> {
        let count: usize = context.get(MODEL_CALL_COUNT).unwrap_or_default();
        if count >= MAX_MODEL_CALLS {
            (self.0.report)(&format!(
                "model call limit: the GM turn stopped after {MAX_MODEL_CALLS} model calls"
            ));
            context.set(DONE, true)?;
            return Ok(TaskResult::new(None, NextAction::ContinueAndExecute));
        }
        context.set(MODEL_CALL_COUNT, count + 1)?;
        let conversation = self.0.turn().conversation.clone();
        match self.0.model.request_tool_calls(&conversation).await {
            Ok(tool_calls) if !tool_calls.is_empty() => {
                self.0
                    .turn()
                    .conversation
                    .push(model::Message::Assistant { tool_calls });
            }
            Ok(_) => context.set(DONE, true)?,
            Err(err) => {
                (self.0.report)(&err.to_string());
                context.set(DONE, true)?;
            }
        }
        Ok(TaskResult::new(None, NextAction::ContinueAndExecute))
    }
}
