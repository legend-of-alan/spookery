//! The MCP endpoint: the GM's connection over MCP streamable HTTP.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{ready, Context, Poll};

use futures_core::Stream;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ClientJsonRpcMessage,
    CustomNotification, GetExtensions, InitializeRequestParams, InitializeResult, ListToolsResult,
    PaginatedRequestParams, ServerConfig, ServerJsonRpcMessage, ServerNotification, Tool,
    ToolsCapability,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::streamable_http_server::session::local::{
    LocalSessionManager, LocalSessionManagerError, SessionError,
};
use rmcp::transport::streamable_http_server::session::{
    ServerSseMessage, SessionId, SessionManager,
};
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData as McpError, ServerHandler};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use super::connection::{self, ConnId, MessageReceiver};
use super::gm;
use super::host::{report_close, Request};
use super::limits::GM_BODY_CAP_BYTES;
use crate::protocol::{ClientMessage, ClientPayload, Role, COMMANDS};

pub(super) async fn serve(
    listener: tokio::net::TcpListener,
    tx: Sender<Request>,
    next_conn_id: Arc<AtomicU64>,
) {
    let (close_tx, mut closes) = unbounded_channel();
    let sessions = Arc::new(GmSessions::new(tx.clone(), next_conn_id, close_tx));
    let service = StreamableHttpService::new(
        move || Ok(Handler::new(tx.clone())),
        Arc::clone(&sessions),
        build_http_config(),
    );
    let app = axum::Router::new().route_service("/mcp", service);
    tokio::select! {
        served = axum::serve(listener, app) => if let Err(error) = served {
            tracing::error!(%error, "the MCP endpoint stopped serving");
        },
        () = async {
            while let Some(id) = closes.recv().await {
                let _ = sessions.close_session(&id).await;
            }
        } => {}
    }
}

fn build_http_config() -> StreamableHttpServerConfig {
    let mut config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(["127.0.0.1"])
        .with_allowed_origins(["http://127.0.0.1:*"]);
    config.max_request_body_bytes = GM_BODY_CAP_BYTES;
    config
}

/// rmcp's local sessions. A session's `GET /mcp` event stream opens its GM connection, which
/// takes the GM claim when it is free, and closing the session answers only after the host has
/// let go of that connection. A session ends on DELETE or when the GM's event stream closes,
/// never on rmcp's keep-alive timeout.
struct GmSessions {
    inner: LocalSessionManager,
    tx: Sender<Request>,
    next_conn_id: Arc<AtomicU64>,
    conn_ids: Mutex<HashMap<SessionId, ConnId>>,
    close_tx: UnboundedSender<SessionId>,
}

impl GmSessions {
    fn new(
        tx: Sender<Request>,
        next_conn_id: Arc<AtomicU64>,
        close_tx: UnboundedSender<SessionId>,
    ) -> Self {
        let mut inner = LocalSessionManager::default();
        inner.session_config.keep_alive = None;
        Self {
            inner,
            tx,
            next_conn_id,
            conn_ids: Mutex::new(HashMap::new()),
            close_tx,
        }
    }
}

/// The GM's event stream: the GM's hello, as one `spook/event` notification over SSE. Every
/// later message waits for the GM's next tool result. It owns its session's GM connection, so
/// when it is dropped the session is closed. A refused stream carries only its refusal and owns
/// nothing.
struct EventStream {
    messages_rx: MessageReceiver,
    /// The session whose GM connection this stream opened, if it opened one.
    mcp_session: Option<(SessionId, UnboundedSender<SessionId>)>,
}

impl Stream for EventStream {
    type Item = ServerSseMessage;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let Some(bytes) = ready!(self.messages_rx.poll_message(cx)) else {
            return Poll::Ready(None);
        };
        let params = serde_json::from_slice(&bytes).expect("the host queues JSON");
        let note = CustomNotification::new("spook/event", Some(params));
        let message =
            ServerJsonRpcMessage::notification(ServerNotification::CustomNotification(note));
        Poll::Ready(Some(ServerSseMessage::from_message(message)))
    }
}

impl Drop for EventStream {
    fn drop(&mut self) {
        if let Some((id, close_tx)) = self.mcp_session.take() {
            let _ = close_tx.send(id);
        }
    }
}

impl SessionManager for GmSessions {
    type Error = LocalSessionManagerError;
    type Transport = <LocalSessionManager as SessionManager>::Transport;

    async fn create_session(&self) -> Result<(SessionId, Self::Transport), Self::Error> {
        self.inner.create_session().await
    }

    async fn initialize_session(
        &self,
        id: &SessionId,
        mut message: ClientJsonRpcMessage,
    ) -> Result<ServerJsonRpcMessage, Self::Error> {
        if let ClientJsonRpcMessage::Request(request) = &mut message {
            let conn_id = ConnId::new(&self.next_conn_id);
            self.conn_ids
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .insert(id.clone(), conn_id);
            request.request.extensions_mut().insert(conn_id);
        }
        self.inner.initialize_session(id, message).await
    }

    async fn has_session(&self, id: &SessionId) -> Result<bool, Self::Error> {
        self.inner.has_session(id).await
    }

    /// Lets go of the session's GM connection. A second call for the same id lets go of nothing.
    async fn close_session(&self, id: &SessionId) -> Result<(), Self::Error> {
        let conn_id = self
            .conn_ids
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .remove(id);
        let closed = self.inner.close_session(id).await;
        if let Some(conn_id) = conn_id {
            report_close(&self.tx, conn_id).await;
        }
        closed
    }

    async fn create_stream(
        &self,
        id: &SessionId,
        message: ClientJsonRpcMessage,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + Sync + 'static, Self::Error> {
        self.inner.create_stream(id, message).await
    }

    async fn accept_message(
        &self,
        id: &SessionId,
        message: ClientJsonRpcMessage,
    ) -> Result<(), Self::Error> {
        self.inner.accept_message(id, message).await
    }

    /// Opens the session's GM connection. A refused one is a stream of one refusal, and it
    /// closes nothing. A DELETE for the session closes the connection after it opens.
    async fn create_standalone_stream(
        &self,
        id: &SessionId,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + Sync + 'static, Self::Error> {
        let (messages_tx, messages_rx) = connection::open_queue();
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        {
            let conn_ids = self.conn_ids.lock().unwrap_or_else(|err| err.into_inner());
            let conn_id = conn_ids
                .get(id)
                .copied()
                .ok_or_else(|| LocalSessionManagerError::SessionNotFound(id.clone()))?;
            self.tx
                .send(Request::Open {
                    conn_id,
                    role: Role::Gm,
                    is_mcp: true,
                    messages_tx,
                    reply: reply_tx,
                })
                .map_err(|_| SessionError::SessionServiceTerminated)?;
        }
        match reply_rx
            .await
            .map_err(|_| SessionError::SessionServiceTerminated)?
        {
            Ok(()) => Ok(EventStream {
                messages_rx,
                mcp_session: Some((id.clone(), self.close_tx.clone())),
            }),
            Err(refused) => {
                let (refusal_tx, messages_rx) = connection::open_queue();
                refusal_tx.send(refused.to_text().into_bytes());
                Ok(EventStream {
                    messages_rx,
                    mcp_session: None,
                })
            }
        }
    }

    async fn resume(
        &self,
        id: &SessionId,
        last_event_id: String,
    ) -> Result<impl Stream<Item = ServerSseMessage> + Send + Sync + 'static, Self::Error> {
        self.inner.resume(id, last_event_id).await
    }
}

/// The error message a tool call gets once the host has closed.
const HOST_CLOSED: &str = "host closed";

struct Handler {
    tx: Sender<Request>,
    conn_id: OnceLock<ConnId>,
}

impl Handler {
    fn new(tx: Sender<Request>) -> Self {
        Self {
            tx,
            conn_id: OnceLock::new(),
        }
    }
}

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::default();
        info.capabilities.tools = Some(ToolsCapability::default());
        info
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, McpError>> + Send + '_ {
        std::future::ready(Ok(ListToolsResult::with_all_items(list_gm_tools())))
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, McpError> {
        let conn_id = context
            .extensions
            .get::<ConnId>()
            .copied()
            .ok_or_else(|| McpError::internal_error("no GM claim", None))?;
        let _ = self.conn_id.set(conn_id);
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }

    /// The tool is the command and its arguments are the command's `args`. The JSON-RPC id is the
    /// message `id`, so the reply's `reply_to` names this call.
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let Some(&conn_id) = self.conn_id.get() else {
            return Err(McpError::internal_error("no GM claim", None));
        };
        let message = ClientMessage {
            id: Some(context.id.to_string()),
            seq: None,
            reply_to: None,
            payload: ClientPayload {
                kind: request.name.into_owned(),
                args: request.arguments.unwrap_or_default(),
            },
        };
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.tx
            .send(Request::ToolCall {
                conn_id,
                message,
                reply: reply_tx,
            })
            .map_err(|_| McpError::internal_error(HOST_CLOSED, None))?;
        let tool_result = reply_rx
            .await
            .map_err(|_| McpError::internal_error(HOST_CLOSED, None))?;
        let result = serde_json::to_value(tool_result).expect("tool result");
        Ok(CallToolResult::structured(result).into())
    }
}

/// One tool per GM command, in the command table's order and named after the command. Its input
/// schema is the command's `args`.
fn list_gm_tools() -> Vec<Tool> {
    COMMANDS
        .iter()
        .filter(|command| command.role == Role::Gm)
        .filter_map(|command| {
            let (about, schema) = gm::describe(command.id)?;
            Some(Tool::new(
                command.id,
                format!("{about} {RESULT_DESCRIPTION}"),
                schema,
            ))
        })
        .collect()
}

const RESULT_DESCRIPTION: &str = "The result lists every message sent this GM since its last call, then every message the command sent it, its reply last. is_missed_truncated says older messages from between calls were dropped. status reads them without doing anything else. Player verbs stay queued until commit. say does not tick. The GET /mcp event stream takes the GM claim when it is free and carries only its hello, whose token takes the claim back within five minutes after the stream drops: call claim with token and last_seq on a new session.";

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;
    use std::sync::{mpsc, Arc};

    use rmcp::model::ProtocolVersion;
    use serde_json::Value;

    use super::serve;
    use crate::connection::ConnId;
    use crate::host::Request;

    /// A stand-in for the host thread with one GM role. It refuses a second
    /// claim while the role is claimed, like the real host, and sends a claiming
    /// GM a hello. On close it tells the test, then holds the claim until the
    /// test lets the release through. The thread ends when every sender to it
    /// is gone.
    fn spawn_fake_host(
        rx: mpsc::Receiver<Request>,
        closed_seen: tokio::sync::mpsc::UnboundedSender<()>,
        let_go: mpsc::Receiver<()>,
    ) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let mut gm_conn_id: Option<ConnId> = None;
            let mut kept = Vec::new();
            for message in rx {
                match message {
                    Request::Open {
                        conn_id,
                        messages_tx: out,
                        reply,
                        ..
                    } => {
                        if gm_conn_id.is_some() {
                            let refused = crate::protocol::HostMessage {
                                id: None,
                                seq: Some(1),
                                reply_to: None,
                                payload: crate::protocol::HostPayload::Refused(
                                    spookery_engine::Reason::GmTaken.into(),
                                ),
                            };
                            let _ = reply.send(Err(Box::new(refused)));
                        } else {
                            gm_conn_id = Some(conn_id);
                            out.send(br#"{"payload":{"kind":"hello"}}"#.to_vec());
                            kept.push(out);
                            let _ = reply.send(Ok(()));
                        }
                    }
                    Request::Close { conn_id, ack, .. } => {
                        let _ = closed_seen.send(());
                        if let_go.recv().is_err() {
                            return;
                        }
                        if gm_conn_id == Some(conn_id) {
                            gm_conn_id = None;
                        }
                        let _ = ack.send(());
                    }
                    _ => {}
                }
            }
        })
    }

    fn initialize_request() -> Value {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": ProtocolVersion::LATEST.as_str(),
                "capabilities": {},
                "clientInfo": { "name": "claim-release", "version": "0" }
            }
        })
    }

    /// One HTTP/1.1 request on its own connection. Returns the raw reply.
    async fn send_http(
        port: u16,
        method: &str,
        session: Option<&str>,
        version: &str,
        body: &str,
    ) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let session = session
            .map(|id| format!("mcp-session-id: {id}\r\n"))
            .unwrap_or_default();
        let request = format!(
            "{method} /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{session}MCP-Protocol-Version: {version}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap_or_else(|err| panic!("connect: {err}"));
        stream
            .write_all(request.as_bytes())
            .await
            .unwrap_or_else(|err| panic!("write: {err}"));
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .await
            .unwrap_or_else(|err| panic!("read: {err}"));
        String::from_utf8_lossy(&raw).into_owned()
    }

    /// Opens a session. Returns its id and the raw reply.
    async fn open(port: u16) -> (Option<String>, String) {
        let raw = send_http(
            port,
            "POST",
            None,
            ProtocolVersion::LATEST.as_str(),
            &initialize_request().to_string(),
        )
        .await;
        let session = raw
            .lines()
            .take_while(|line| !line.is_empty())
            .find_map(|line| {
                let (header, value) = line.split_once(':')?;
                header
                    .eq_ignore_ascii_case("mcp-session-id")
                    .then(|| value.trim().to_string())
            });
        (session, raw)
    }

    /// Opens the session's event stream, which claims the GM role, and leaves it
    /// open. Returns the socket and the stream through its first event.
    /// Dropping the socket closes it, like a GM process that dies.
    async fn open_event_stream(
        port: u16,
        session: &str,
        version: &str,
    ) -> (tokio::net::TcpStream, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let request = format!(
            "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nmcp-session-id: {session}\r\nMCP-Protocol-Version: {version}\r\nAccept: text/event-stream\r\n\r\n"
        );
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap_or_else(|err| panic!("connect: {err}"));
        stream
            .write_all(request.as_bytes())
            .await
            .unwrap_or_else(|err| panic!("write: {err}"));
        let mut raw = Vec::new();
        let mut buffer = [0u8; 512];
        loop {
            let read = stream
                .read(&mut buffer)
                .await
                .unwrap_or_else(|err| panic!("read: {err}"));
            raw.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&raw);
            let has_event = text
                .split_once("spook/event")
                .is_some_and(|(_, rest)| rest.contains("\n\n"));
            if read == 0 || has_event {
                break;
            }
        }
        let head = String::from_utf8_lossy(&raw).into_owned();
        assert!(
            head.contains(" 200 "),
            "the event stream did not open\n{head}"
        );
        (stream, head)
    }

    fn read_negotiated_version(body: &str) -> String {
        body.lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .chain(std::iter::once(body))
            .filter_map(|text| serde_json::from_str::<Value>(text.trim()).ok())
            .find_map(|value| {
                value["result"]["protocolVersion"]
                    .as_str()
                    .map(str::to_string)
            })
            .unwrap_or_else(|| panic!("no protocol version\n{body}"))
    }

    async fn bind_endpoint() -> (
        u16,
        tokio::sync::mpsc::UnboundedReceiver<()>,
        mpsc::Sender<()>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|err| panic!("bind: {err}"));
        let port = listener
            .local_addr()
            .unwrap_or_else(|err| panic!("addr: {err}"))
            .port();
        let (tx, rx) = mpsc::channel();
        let (closed_tx, closed_seen) = tokio::sync::mpsc::unbounded_channel();
        let (let_go, stay) = mpsc::channel();
        spawn_fake_host(rx, closed_tx, stay);
        tokio::spawn(serve(listener, tx, Arc::new(AtomicU64::new(1))));
        (port, closed_seen, let_go)
    }

    /// Opens a session and completes its handshake. It holds no claim yet.
    async fn open_session(port: u16) -> (String, String) {
        let (session, body) = open(port).await;
        let session = session.unwrap_or_else(|| panic!("no session\n{body}"));
        let version = read_negotiated_version(&body);
        let initialized = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        let reply = send_http(
            port,
            "POST",
            Some(&session),
            &version,
            &initialized.to_string(),
        )
        .await;
        assert!(reply.contains(" 202 "), "initialized was refused\n{reply}");
        (session, version)
    }

    /// A session whose event stream holds the GM claim.
    async fn connect_gm(port: u16) -> (String, String, tokio::net::TcpStream) {
        let (session, version) = open_session(port).await;
        let (events, head) = open_event_stream(port, &session, &version).await;
        assert!(head.contains("\"hello\""), "the GM did not connect\n{head}");
        (session, version, events)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_gm_that_drops_the_stream_tells_the_host() {
        let (port, mut closed_seen, let_go) = bind_endpoint().await;
        let (_session, _version, events) = connect_gm(port).await;

        drop(events);
        assert!(
            closed_seen.recv().await.is_some(),
            "the host never heard the stream close"
        );
        let_go
            .send(())
            .unwrap_or_else(|err| panic!("let go: {err}"));

        connect_gm(port).await;
    }

    #[tokio::test]
    async fn a_quiet_gm_keeps_the_claim() {
        let (port, mut closed_seen, _let_go) = bind_endpoint().await;
        let (session, version, _events) = connect_gm(port).await;

        tokio::time::pause();
        tokio::time::sleep(std::time::Duration::from_secs(301)).await;
        tokio::time::resume();

        let list = serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
        let reply = send_http(port, "POST", Some(&session), &version, &list.to_string()).await;
        assert!(
            reply.contains("\"tools\""),
            "the quiet GM lost its session\n{reply}"
        );
        assert!(
            closed_seen.try_recv().is_err(),
            "the quiet GM lost the claim"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_gm_can_connect_again_as_soon_as_delete_answers() {
        let (port, mut closed_seen, let_go) = bind_endpoint().await;
        let (session, version, _events) = connect_gm(port).await;

        let mut delete =
            tokio::spawn(
                async move { send_http(port, "DELETE", Some(&session), &version, "").await },
            );

        tokio::select! {
            biased;
            reply = &mut delete => {
                panic!("DELETE answered before the claim release was confirmed\n{reply:?}");
            }
            seen = closed_seen.recv() => {
                assert!(seen.is_some(), "the claim was never released");
            }
        }
        assert!(
            !delete.is_finished(),
            "DELETE answered while the host thread still held the claim"
        );

        let_go
            .send(())
            .unwrap_or_else(|err| panic!("let go: {err}"));
        let reply = delete
            .await
            .unwrap_or_else(|err| panic!("DELETE task: {err}"));
        let status = reply.lines().next().unwrap_or("");
        assert!(
            status.contains(" 200 ") || status.contains(" 202 ") || status.contains(" 204 "),
            "DELETE did not answer with success\n{reply}"
        );

        connect_gm(port).await;
    }
}
