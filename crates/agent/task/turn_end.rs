//! The `turn_end` node.

use std::sync::Arc;

use async_trait::async_trait;
use graph_flow::{NextAction, Task, TaskResult};

use crate::protocol::HostPayload;
use crate::turn::TURN_END;
use crate::{Agent, Connection, Model};

/// Ends the turn: commits a queued verb, and keeps the `committed` reply for the next
/// observation.
pub(crate) struct TurnEnd<M, Conn>(pub(crate) Arc<Agent<M, Conn>>);

#[async_trait]
impl<M: Model, Conn: Connection> Task for TurnEnd<M, Conn> {
    fn id(&self) -> &str {
        TURN_END
    }

    async fn run(&self, _context: graph_flow::Context) -> graph_flow::Result<TaskResult> {
        if let Some(HostPayload::Committed(commit)) = self.0.commit_queued_verbs().await? {
            self.0.state().last_commit = Some(commit);
        }
        Ok(TaskResult::new(None, NextAction::End))
    }
}
