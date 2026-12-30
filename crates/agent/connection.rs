//! The GM's connection to the host, as the client implements it.

use std::fmt;
use std::future::Future;

use tokio::time::{error::Elapsed, Instant};

use crate::protocol::{ClientMessage, HostMessage};

/// The GM's connection to the host: the host's one ordered stream of messages, as the
/// client carries it.
pub trait Connection: Send + Sync + 'static {
    fn send(&self, message: ClientMessage) -> impl Future<Output = Result<(), Error>> + Send;
    /// The host's next message. `None` when the host closed the connection.
    fn recv(&self) -> impl Future<Output = Option<Result<HostMessage, Error>>> + Send;
    /// What `recv` returns, or `Elapsed` when no message has come by `deadline`. The default drops
    /// its `recv` at `deadline`, so a client whose `recv` is not cancel safe writes its own.
    fn recv_deadline(
        &self,
        deadline: Instant,
    ) -> impl Future<Output = Result<Option<Result<HostMessage, Error>>, Elapsed>> + Send {
        tokio::time::timeout_at(deadline, self.recv())
    }
}

/// Returned from a client's `Connection` to the agent: why it could not send or read.
/// Display is the client's line for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
