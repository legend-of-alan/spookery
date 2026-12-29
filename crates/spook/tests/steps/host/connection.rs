use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use spookery::protocol::ClientMessage;
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use super::wait;
use crate::support;

/// One WebSocket connection to the game port's `/player` or `/gm`. A reader thread
/// appends each message the host sends to `text`, one line each, and `pong` for each pong.
pub struct Connection {
    writer: Mutex<WebSocket<TcpStream>>,
    /// A connection that stops reading keeps its reading socket here, unread.
    idle_reader: Option<WebSocket<TcpStream>>,
    pub text: Arc<Mutex<String>>,
    /// Set once the host closed the connection.
    pub closed: Arc<AtomicBool>,
    next_id: AtomicU64,
}

/// Closes the socket, so the reader ends and the host sees the connection close.
impl Drop for Connection {
    fn drop(&mut self) {
        let writer = self.writer.lock().unwrap_or_else(|err| err.into_inner());
        let _ = writer.get_ref().shutdown(std::net::Shutdown::Both);
    }
}

impl Connection {
    /// Dials `/{endpoint}` on the game port and starts the reader. The login is the first line.
    pub async fn open(port: u16, endpoint: &str) -> Self {
        let endpoint = endpoint.to_string();
        support::run_blocking(move || {
            let stream = TcpStream::connect(("127.0.0.1", port))
                .unwrap_or_else(|err| panic!("connect {port}: {err}"));
            Self::from_stream(stream, port, &endpoint, true)
        })
        .await
    }

    /// Opens `/{endpoint}` over a connected `stream`. Without `start_reader`, nothing reads what the
    /// host sends.
    pub fn from_stream(stream: TcpStream, port: u16, endpoint: &str, start_reader: bool) -> Self {
        stream
            .set_nodelay(true)
            .unwrap_or_else(|err| panic!("nodelay: {err}"));
        let writer = stream
            .try_clone()
            .unwrap_or_else(|err| panic!("clone: {err}"));
        let url = format!("ws://127.0.0.1:{port}/{endpoint}");
        let (mut reader, _) = tungstenite::client(url, stream)
            .unwrap_or_else(|err| panic!("{endpoint} connection: {err}"));
        let text = Arc::new(Mutex::new(String::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let (reader_text, reader_closed) = (Arc::clone(&text), Arc::clone(&closed));
        let writer = Mutex::new(WebSocket::from_raw_socket(writer, Role::Client, None));
        if !start_reader {
            return Self {
                writer,
                idle_reader: Some(reader),
                text,
                closed,
                next_id: AtomicU64::new(1),
            };
        }
        std::thread::spawn(move || {
            loop {
                match reader.read() {
                    Ok(Message::Text(line)) => push_line(&reader_text, &line),
                    Ok(Message::Pong(_)) => push_line(&reader_text, "pong"),
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            reader_closed.store(true, Ordering::SeqCst);
        });
        Self {
            writer,
            idle_reader: None,
            text,
            closed,
            next_id: AtomicU64::new(1),
        }
    }

    /// Sends `command` with `args` under the next id, and returns that id.
    pub fn send(&self, command: &str, args: Value) -> String {
        let id = format!("t{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let message = ClientMessage::new(&id, command, args);
        let text = serde_json::to_string(&message).unwrap_or_else(|err| panic!("{command}: {err}"));
        self.send_raw(Message::text(text));
        id
    }

    /// Sends one WebSocket message as it is.
    pub fn send_raw(&self, message: Message) {
        self.try_send_raw(message)
            .unwrap_or_else(|err| panic!("send: {err}"));
    }

    /// Sends one WebSocket message as it is, or the error a closed connection gives.
    pub fn try_send_raw(&self, message: Message) -> tungstenite::Result<()> {
        let mut writer = self.writer.lock().unwrap_or_else(|err| err.into_inner());
        writer.send(message)
    }

    /// Closes the sending half, and waits until the host has let go of the connection and
    /// closed it.
    pub async fn close(self) {
        {
            let writer = self.writer.lock().unwrap_or_else(|err| err.into_inner());
            let _ = writer.get_ref().shutdown(std::net::Shutdown::Write);
        }
        self.wait_closed().await;
    }

    /// Waits until the host has closed this connection.
    pub async fn wait_closed(&self) {
        wait::until("the host to close the connection", async || {
            self.closed
                .load(Ordering::SeqCst)
                .then_some(())
                .ok_or("still open")
        })
        .await;
    }

    pub fn text_offset(&self) -> usize {
        support::read_text(&self.text).len()
    }

    /// Waits for the reply to the message `id` named, and returns its line.
    pub async fn wait_reply(&self, id: &str) -> String {
        let tag = format!("\"reply_to\":\"{id}\"");
        wait::until(&format!("the reply to {id}"), async || {
            let text = support::read_text(&self.text);
            text.lines()
                .find(|line| line.contains(&tag))
                .map(str::to_string)
                .ok_or(text)
        })
        .await
    }
}

pub(super) fn push_line(slot: &Arc<Mutex<String>>, line: &str) {
    let mut text = slot.lock().unwrap_or_else(|err| err.into_inner());
    text.push_str(line);
    if !line.ends_with('\n') {
        text.push('\n');
    }
}
