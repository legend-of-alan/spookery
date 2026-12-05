//! The `tool_result` node.

use std::sync::Arc;

use async_trait::async_trait;
use graph_flow::{NextAction, Task, TaskResult};

use crate::model;
use crate::tool;
use crate::turn::TOOL_RESULT;
use crate::{Agent, Connection, Model};

/// Runs the first waiting tool call, through the host or locally, and adds its one
/// tool result to the conversation. The turn graph's node, not `protocol::ToolResult`, the MCP
/// tool call's reply.
pub(crate) struct ToolResult<M, Conn>(pub(crate) Arc<Agent<M, Conn>>);

#[async_trait]
impl<M: Model, Conn: Connection> Task for ToolResult<M, Conn> {
    fn id(&self) -> &str {
        TOOL_RESULT
    }

    async fn run(&self, _context: graph_flow::Context) -> graph_flow::Result<TaskResult> {
        let call = self
            .0
            .turn()
            .next_call()
            .expect("the graph runs a tool call only when one waits");
        let content = tool::call(&self.0, &call).await?;
        self.0.turn().conversation.push(model::Message::Tool {
            tool_call_id: call.id,
            content,
        });
        Ok(TaskResult::new(None, NextAction::ContinueAndExecute))
    }
}
