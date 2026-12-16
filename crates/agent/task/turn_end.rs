//! The `turn_end` node.

use std::sync::Arc;

use async_trait::async_trait;
use graph_flow::{NextAction, Task, TaskResult};

use crate::turn::TURN_END;
use crate::{Agent, Connection, Model};

/// Ends the turn: unless the turn already committed, commits once the round waits for no one.
pub(crate) struct TurnEnd<M, Conn>(pub(crate) Arc<Agent<M, Conn>>);

#[async_trait]
impl<M: Model, Conn: Connection> Task for TurnEnd<M, Conn> {
    fn id(&self) -> &str {
        TURN_END
    }

    async fn run(&self, _context: graph_flow::Context) -> graph_flow::Result<TaskResult> {
        let is_committed = self.0.state().is_committed_this_turn;
        if !is_committed {
            self.0.commit_if_ready().await?;
        }
        Ok(TaskResult::new(None, NextAction::End))
    }
}
