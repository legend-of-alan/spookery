//! The human client end of a claim: messages as text, the `spook play` and `spook gm` terminals,
//! the `spook play` game window, and the HTTP model the AI GM plays through.

use std::fmt;
use std::io;

pub mod gm;
pub mod http_model;
pub mod player;
use spookery_protocol as protocol;
pub mod terminal;
pub mod text;

use spookery_client_net::ws;

/// A client failure: what `player::play`, `gm::play`, the terminals and `HttpModel` return to
/// `spook`. Display is the line `spook` prints for it.
#[derive(Debug)]
pub enum Error {
    /// The terminal could not be read or drawn.
    Io(io::Error),
    /// The game port connection failed.
    Connection(ws::Error),
    /// Any other failure, as the line to print.
    Message(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(err) => err.fmt(f),
            Error::Connection(err) => err.fmt(f),
            Error::Message(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for Error {}

impl From<ws::Error> for Error {
    fn from(err: ws::Error) -> Self {
        Error::Connection(err)
    }
}

/// Stdin lines, read on a plain thread so exit never waits for the next Enter.
fn spawn_stdin_reader() -> tokio::sync::mpsc::UnboundedReceiver<String> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in io::stdin().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    rx
}
