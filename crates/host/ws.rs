//! The game port: the WebSocket endpoints `/player` and `/gm`, and the assets beside
//! them. One text message is one `ClientMessage` in and one `HostMessage` out. It frames messages
//! and knows no rules.

use std::io;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::serve::ListenerExt;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use spookery_engine::Reason;
use tokio::sync::mpsc::UnboundedSender;

use super::connection::{self, write_messages, ConnId};
use super::host::{report_close, MessageRefusal, Request};
use super::limits::{
    wait_for_token, TokenBucket, BURST, CLIENT_MESSAGE_CAP_BYTES, KEEPALIVE, MESSAGE_CAP_BYTES,
    RATE_PER_SEC, REQUESTED_SEND_BUFFER_BYTES,
};
use crate::protocol::{ClientMessage, Role};

#[derive(Clone)]
struct Acceptor {
    requests_tx: UnboundedSender<Request>,
    next_conn_id: Arc<AtomicU64>,
    first_message_timeout: Duration,
}

/// Serve the endpoints and `assets_router` until the listener fails.
pub(super) async fn serve(
    listener: tokio::net::TcpListener,
    requests_tx: UnboundedSender<Request>,
    first_message_timeout: Duration,
    assets_router: axum::Router,
) {
    let acceptor = Acceptor {
        requests_tx,
        next_conn_id: Arc::new(AtomicU64::new(1)),
        first_message_timeout,
    };
    let app = axum::Router::new()
        .route("/{endpoint}", axum::routing::get(upgrade))
        .with_state(acceptor)
        .merge(assets_router);
    let listener = listener.tap_io(|stream| {
        if let Err(error) = set_socket_options(stream) {
            tracing::warn!(%error, "could not set socket options");
        }
    });
    if let Err(error) = axum::serve(listener, app).await {
        tracing::error!(%error, "the game port stopped serving");
    }
}

/// Sends small messages at once, drops a peer that stops answering keepalive probes, and
/// asks for a small send buffer so a client that stops reading fills its queue. The OS may
/// grant more, and the queue's byte cap still drops that connection.
fn set_socket_options(stream: &tokio::net::TcpStream) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let socket = socket2::SockRef::from(stream);
    socket.set_tcp_keepalive(&KEEPALIVE)?;
    socket.set_send_buffer_size(REQUESTED_SEND_BUFFER_BYTES)
}

async fn upgrade(
    State(acceptor): State<Acceptor>,
    Path(endpoint): Path<String>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
) -> Response {
    let role = match endpoint.as_str() {
        "player" => Role::Pc,
        "gm" => Role::Gm,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if !is_loopback(&headers) {
        let (host, origin) = (headers.get(header::HOST), headers.get(header::ORIGIN));
        tracing::debug!(?host, ?origin, "refused a connection from outside loopback");
        return StatusCode::FORBIDDEN.into_response();
    }
    socket
        .max_message_size(MESSAGE_CAP_BYTES)
        .max_frame_size(MESSAGE_CAP_BYTES)
        .write_buffer_size(0)
        .on_upgrade(move |socket| run(socket, acceptor, role))
}

/// The `Host` is `127.0.0.1`, and a browser's `Origin`, when it sends one, is too, so a page
/// on another site cannot reach the game port through a name that resolves to loopback.
pub(super) fn is_loopback(headers: &HeaderMap) -> bool {
    let matches_host = |value: Option<&str>, prefix: &str| {
        value
            .and_then(|value| value.strip_prefix(prefix))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
    };
    let text = |header| headers.get(header).and_then(|value| value.to_str().ok());
    matches_host(text(header::HOST), "127.0.0.1")
        && (headers.get(header::ORIGIN).is_none()
            || matches_host(text(header::ORIGIN), "http://127.0.0.1"))
}

async fn run(socket: WebSocket, acceptor: Acceptor, role: Role) {
    let conn_id = ConnId::new(&acceptor.next_conn_id);
    let (messages_tx, messages_rx) = connection::open_queue();
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    let open = Request::Open {
        conn_id,
        role,
        messages_tx,
        reply: reply_tx,
    };
    if acceptor.requests_tx.send(open).is_err() {
        return;
    }
    let Ok(opened) = reply_rx.await else {
        return;
    };
    let (mut sink, mut stream) = socket.split();
    if let Err(refused) = opened {
        let _ = sink.send(Message::text(refused.to_text())).await;
        let _ = sink.close().await;
        return;
    }
    let mut cancel_rx = messages_rx.cancel.clone();
    let writer = tokio::spawn(write_messages(
        async move |text: String| sink.send(Message::text(text)).await.is_ok(),
        messages_rx,
    ));
    let mut bucket = TokenBucket::new(RATE_PER_SEC, BURST);
    let mut sent_message = false;
    let first_message_deadline = tokio::time::Instant::now() + acceptor.first_message_timeout;
    loop {
        if !wait_for_token(&mut bucket, &mut cancel_rx).await {
            break;
        }
        let received = tokio::select! {
            biased;
            _ = cancel_rx.changed() => break,
            () = tokio::time::sleep_until(first_message_deadline), if !sent_message => {
                tracing::debug!(conn_id = %conn_id, "closed a connection that sent no message");
                report_close(&acceptor.requests_tx, conn_id).await;
                break;
            }
            received = stream.next() => received,
        };
        let message = match received {
            Some(Ok(Message::Text(text))) => read_message(&text),
            Some(Ok(Message::Binary(_))) => Err(MessageRefusal {
                id: None,
                code: Reason::Schema,
            }),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
            Some(Ok(Message::Close(_)) | Err(_)) | None => {
                report_close(&acceptor.requests_tx, conn_id).await;
                break;
            }
        };
        sent_message = true;
        let _ = bucket.try_take(tokio::time::Instant::now());
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        let request = Request::Message {
            conn_id,
            message,
            reply: reply_tx,
        };
        if acceptor.requests_tx.send(request).is_err() || reply_rx.await.is_err() {
            break;
        }
    }
    let _ = writer.await;
}

/// One client message, read by serde_json. One over `CLIENT_MESSAGE_CAP_BYTES` is `LINE_TOO_LONG`,
/// and one that does not parse is `SCHEMA`, with the `id` it named when it named one.
fn read_message(text: &str) -> Result<ClientMessage, MessageRefusal> {
    let id = || {
        let value: Value = serde_json::from_str(text).ok()?;
        Some(value.get("id")?.as_str()?.to_string())
    };
    if text.len() > CLIENT_MESSAGE_CAP_BYTES {
        return Err(MessageRefusal {
            id: None,
            code: Reason::LineTooLong,
        });
    }
    serde_json::from_str(text).map_err(|_| MessageRefusal {
        id: id(),
        code: Reason::Schema,
    })
}

#[cfg(test)]
mod tests {
    use axum::http::{header, HeaderMap, HeaderValue};

    use super::{is_loopback, read_message};

    fn build_headers(host: &str, origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_str(host).unwrap());
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, HeaderValue::from_str(origin).unwrap());
        }
        headers
    }

    #[test]
    fn only_a_loopback_host_and_origin_may_open_a_connection() {
        assert!(is_loopback(&build_headers("127.0.0.1:9737", None)));
        assert!(is_loopback(&build_headers(
            "127.0.0.1:9737",
            Some("http://127.0.0.1:8000")
        )));
        assert!(!is_loopback(&build_headers("localhost:9737", None)));
        assert!(!is_loopback(&build_headers("127.0.0.10:9737", None)));
        assert!(!is_loopback(&build_headers(
            "127.0.0.1:9737",
            Some("http://evil.example")
        )));
    }

    #[test]
    fn an_unreadable_message_keeps_the_id_it_named() {
        let named = read_message(r#"{"id":"c1","payload":{"kind":7}}"#).unwrap_err();
        assert_eq!(named.id.as_deref(), Some("c1"));
        assert!(read_message("not json").unwrap_err().id.is_none());
        assert!(read_message(r#"{"id":"c2","payload":{"kind":"wait"}}"#).is_ok());
    }
}
