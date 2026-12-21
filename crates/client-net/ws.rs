//! The client side of a connection over `/player` or `/gm` on the game port.

use std::fmt;
use std::io::{self, ErrorKind};
use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use spookery_protocol::{
    ClientMessage, Code, HostMessage, HostPayload, Reason, Refusal, RECONNECT_WINDOW,
};

/// How long opening a connection, or claiming or releasing a PC over it, may take.
pub const CONNECTION_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a GM waits before it opens `/gm` again after a `GM_TAKEN` refusal or a timed-out open.
const GM_REOPEN_DELAY: Duration = Duration::from_millis(500);

/// A connection failure: what `Connection` returns to the client that holds it. Display is the
/// line `spook` prints for it.
#[derive(Debug)]
pub enum Error {
    /// The connection could not be opened: the host could not be dialed, closed it before its
    /// hello, or took longer than `CONNECTION_TIMEOUT`.
    Open(io::Error),
    /// The host refused the connection. Display is the refusal's sentence.
    Refused(Refusal),
    /// A message that is no `HostMessage`, with the JSON the host sent.
    Unreadable(Value),
    /// The open connection could not be read or written, or a release or a GM claim by token
    /// took longer than `CONNECTION_TIMEOUT`.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Open(err) | Error::Io(err) => err.fmt(f),
            Error::Refused(refusal) => refusal.fmt(f),
            Error::Unreadable(json) => json.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

/// One open connection: `/player` or `/gm` on the game port.
pub struct Connection {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

impl Connection {
    /// Dial `ws://<addr>/<endpoint>` and read the hello, within `CONNECTION_TIMEOUT`. A refused
    /// GM claim is `Error::Refused`.
    pub async fn open(addr: SocketAddr, endpoint: &str) -> Result<(Self, HostMessage), Error> {
        let opening = async {
            let url = format!("ws://{addr}/{endpoint}");
            let (socket, _) = tokio_tungstenite::connect_async(url)
                .await
                .map_err(|err| Error::Open(io::Error::other(err)))?;
            let mut connection = Self { socket, next_id: 1 };
            match connection.recv().await {
                Some(Ok(HostMessage {
                    payload: HostPayload::Refused(refusal),
                    ..
                })) => Err(Error::Refused(refusal)),
                Some(Ok(hello)) => Ok((connection, hello)),
                Some(Err(err)) => Err(err),
                None => Err(Error::Open(io::Error::other("NOT_IN_SPEC"))),
            }
        };
        tokio::time::timeout(CONNECTION_TIMEOUT, opening)
            .await
            .unwrap_or_else(|_| {
                Err(Error::Open(io::Error::new(
                    ErrorKind::TimedOut,
                    "Opening the connection timed out.",
                )))
            })
    }

    /// Opens `/gm` again at `addr` and takes the GM claim back with its `claim_token`, after the last
    /// `seq` the GM read. While the host refuses `GM_TAKEN`, because it has not yet seen the old
    /// connection drop, or while opening the connection times out, it opens again until
    /// `RECONNECT_WINDOW` has passed. Returns the
    /// connection and every message up to the claim's `status` reply, that reply last, all within
    /// `CONNECTION_TIMEOUT` of the open. The hello the new connection read comes first. A refused
    /// claim is `Error::Refused`.
    pub async fn claim_gm_by_token(
        addr: SocketAddr,
        claim_token: &str,
        last_seq: u64,
    ) -> Result<(Self, Vec<HostMessage>), Error> {
        let started = tokio::time::Instant::now();
        let connection = loop {
            match Self::open(addr, "gm").await {
                Err(Error::Refused(refusal))
                    if refusal.code == Code::Known(Reason::GmTaken)
                        && started.elapsed() < RECONNECT_WINDOW =>
                {
                    tokio::time::sleep(GM_REOPEN_DELAY).await;
                }
                Err(Error::Open(error))
                    if error.kind() == ErrorKind::TimedOut
                        && started.elapsed() < RECONNECT_WINDOW =>
                {
                    tokio::time::sleep(GM_REOPEN_DELAY).await;
                }
                opened => break opened?,
            }
        };
        let (mut connection, hello) = connection;
        let args = serde_json::json!({ "token": claim_token, "last_seq": last_seq });
        let id = connection.send("claim", args).await?;
        let claiming = async {
            let mut messages = vec![hello];
            while let Some(message) = connection.recv().await.transpose()? {
                if message.reply_to.as_deref() != Some(id.as_str()) {
                    messages.push(message);
                    continue;
                }
                if let HostPayload::Refused(refusal) = message.payload {
                    return Err(Error::Refused(refusal));
                }
                messages.push(message);
                return Ok(messages);
            }
            Err(Error::Io(io::Error::new(
                ErrorKind::UnexpectedEof,
                "The host closed the connection before the GM claim was taken back.",
            )))
        };
        let messages = tokio::time::timeout(CONNECTION_TIMEOUT, claiming)
            .await
            .unwrap_or_else(|_| {
                Err(Error::Io(io::Error::new(
                    ErrorKind::TimedOut,
                    "Taking the GM claim back timed out.",
                )))
            })?;
        Ok((connection, messages))
    }

    /// Send `command` with `args`, a JSON object, under the next id. Returns that id.
    pub async fn send(&mut self, command: &str, args: Value) -> Result<String, Error> {
        let id = format!("c{}", self.next_id);
        self.next_id += 1;
        self.send_message(&ClientMessage::new(&id, command, args))
            .await?;
        Ok(id)
    }

    /// Send one message as it is.
    pub async fn send_message(&mut self, message: &ClientMessage) -> Result<(), Error> {
        let text = serde_json::to_string(message).expect("a ClientMessage always serializes");
        self.socket
            .send(Message::text(text))
            .await
            .map_err(|err| Error::Io(io::Error::other(err)))
    }

    /// Send `release` and wait for its reply within `CONNECTION_TIMEOUT`, so the claim is released
    /// once this returns. A host that is already gone holds nothing to give back.
    pub async fn release(&mut self) -> Result<(), Error> {
        let Ok(id) = self.send("release", serde_json::json!({})).await else {
            return Ok(());
        };
        let releasing = async {
            while let Some(Ok(message)) = self.recv().await {
                if message.reply_to.as_deref() == Some(id.as_str()) {
                    break;
                }
            }
        };
        tokio::time::timeout(CONNECTION_TIMEOUT, releasing)
            .await
            .map_err(|_| {
                Error::Io(io::Error::new(
                    ErrorKind::TimedOut,
                    "Releasing the character timed out.",
                ))
            })
    }

    /// The next message, or the text of one that could not be read as `Error::Unreadable`.
    /// `None` when the host closes the connection, with or without a close frame or by a reset, and
    /// `Error::Io` when the connection fails. Cancel safe.
    pub async fn recv(&mut self) -> Option<Result<HostMessage, Error>> {
        loop {
            let text = match self.socket.next().await? {
                Ok(Message::Text(text)) => text,
                Ok(Message::Close(_))
                | Err(
                    tungstenite::Error::ConnectionClosed
                    | tungstenite::Error::AlreadyClosed
                    | tungstenite::Error::Protocol(ProtocolError::ResetWithoutClosingHandshake),
                ) => return None,
                Err(tungstenite::Error::Io(err))
                    if matches!(
                        err.kind(),
                        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                    ) =>
                {
                    return None
                }
                Err(err) => return Some(Err(Error::Io(io::Error::other(err)))),
                Ok(_) => continue,
            };
            return Some(serde_json::from_str(&text).map_err(|_| {
                Error::Unreadable(
                    serde_json::from_str(&text).unwrap_or(Value::String(text.to_string())),
                )
            }));
        }
    }
}
