//! How the host sends: every message but a hello takes the next `seq` from the host's one
//! counter, a PC's claim keeps a copy for a reconnect, the GM claim keeps a `say` or `round`
//! while its connection is gone, and the message goes to its connection, to the MCP tool call's
//! result, or to an MCP GM's next tool result.

use std::io::Write;

use spookery_engine::{tape, ActorId};

use super::Host;
use crate::connection::ConnId;
use crate::message_payload;
use crate::protocol::{HostMessage, HostPayload};

impl Host {
    /// The one speech path: the host's tape line, then one `say` with one `seq` to the GM and
    /// to each player who hears it. The sender's copy is its reply.
    pub(super) fn notify_recipients(
        &mut self,
        speech: &tape::Line,
        sender: Option<(ConnId, Option<String>)>,
    ) {
        let _ = writeln!(self.out, "{}", tape::emit(speech));
        let _ = self.out.flush();
        let seq = self.next_seq();
        let (sender_conn_id, id) = sender.unzip();
        let id = id.flatten();
        let reply_to = |conn_id: ConnId| {
            (sender_conn_id == Some(conn_id))
                .then(|| id.clone())
                .flatten()
        };
        let recipients: Vec<(ActorId, Option<ConnId>)> = self
            .claims
            .pc_claims
            .iter()
            .filter(|claim| {
                speech.recipient_ids.iter().any(|id| claim.actor_id == **id)
                    || claim
                        .conn_id
                        .is_some_and(|conn_id| sender_conn_id == Some(conn_id))
            })
            .map(|claim| (claim.actor_id.clone(), claim.conn_id))
            .collect();
        if self.claims.gm_claim.is_some() {
            let payload = HostPayload::Say(message_payload::build_speech(speech, true));
            let gm_reply_to = self.claims.gm_conn_id().and_then(reply_to);
            self.send_to_gm(stamp_message(seq, gm_reply_to, payload));
        }
        for (actor_id, conn_id) in recipients {
            let payload = HostPayload::Say(message_payload::build_speech(speech, false));
            let message = stamp_message(seq, conn_id.and_then(reply_to), payload);
            self.send_to_pc(&actor_id, message);
        }
    }

    /// Tells the GM who is present now, and the host.
    pub(super) fn announce_presence(&mut self) {
        if self.claims.gm_conn_id().is_some() {
            let seq = self.next_seq();
            let payload = HostPayload::Presence {
                actors_present: self
                    .claims
                    .build_presence()
                    .actors_present
                    .into_iter()
                    .map(String::from)
                    .collect(),
            };
            self.send_to_gm(stamp_message(seq, None, payload));
        }
        self.write_digest(&[]);
    }

    /// The next `seq`.
    pub(super) fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// The reply to the message `id` named. One to a connection that drives a claim goes
    /// to that PC.
    pub(super) fn reply(&mut self, conn_id: ConnId, id: Option<String>, payload: HostPayload) {
        if let HostPayload::Refused(refused) = &payload {
            tracing::debug!(conn_id = %conn_id, code = refused.code.as_str(), "refused");
        }
        let seq = self.next_seq();
        let message = stamp_message(seq, id, payload);
        match self
            .claims
            .get_pc_claim(conn_id)
            .map(|claim| claim.actor_id.clone())
        {
            Some(actor_id) => self.send_to_pc(&actor_id, message),
            None => self.send(conn_id, message),
        }
    }

    /// A message that answers nothing.
    pub(super) fn notify(&mut self, conn_id: ConnId, payload: HostPayload) {
        self.reply(conn_id, None, payload);
    }

    /// A message that answers nothing, to a PC.
    pub(super) fn notify_pc(&mut self, actor_id: &ActorId, payload: HostPayload) {
        let seq = self.next_seq();
        self.send_to_pc(actor_id, stamp_message(seq, None, payload));
    }

    /// Keeps the message on the PC's claim for a reconnect, and sends it if a connection
    /// drives that claim.
    pub(super) fn send_to_pc(&mut self, actor_id: &ActorId, message: HostMessage) {
        let Some(claim) = self.claims.get_actor_claim_mut(actor_id) else {
            return;
        };
        claim.keep(&message);
        if let Some(conn_id) = claim.conn_id {
            self.send(conn_id, message);
        }
    }

    /// Sends the message to the GM claim's connection. While that connection is gone, the
    /// claim keeps a `say` or a `round` for the GM's return.
    pub(super) fn send_to_gm(&mut self, message: HostMessage) {
        let Some(claim) = self.claims.gm_claim.as_mut() else {
            return;
        };
        match claim.conn_id {
            Some(conn_id) => self.send(conn_id, message),
            None if matches!(
                message.payload,
                HostPayload::Say(_) | HostPayload::Round { .. }
            ) =>
            {
                claim.keep(&message);
            }
            None => {}
        }
    }

    /// A message to an MCP tool call's connection goes in that call's result, and one to an MCP
    /// GM between its calls waits on the GM claim for its next result. A `status` holds the
    /// `pack` only the first time one goes to that connection. A full or closed queue drops that
    /// connection. The host does not wait.
    pub(super) fn send(&mut self, conn_id: ConnId, mut message: HostMessage) {
        if let HostPayload::Status(status) = &mut message.payload {
            let mut connections = self.claims.connections.iter_mut();
            if let Some(connection) = connections.find(|connection| connection.id == conn_id) {
                if std::mem::replace(&mut connection.is_pack_sent, true) {
                    status.pack = None;
                }
            }
        }
        if let Some((_, tool_result)) = self
            .tool_call
            .as_mut()
            .filter(|(tool_call_conn_id, _)| *tool_call_conn_id == conn_id)
        {
            return tool_result.messages.push(message);
        }
        let is_mcp =
            (self.claims.get_connection(conn_id)).is_some_and(|connection| connection.is_mcp);
        if let Some(claim) =
            (self.claims.gm_claim.as_mut()).filter(|claim| is_mcp && claim.conn_id == Some(conn_id))
        {
            return claim.keep_between_calls(message);
        }
        let bytes = message.to_text().into_bytes();
        if self
            .claims
            .get_connection(conn_id)
            .is_some_and(|connection| !connection.out.send(bytes))
        {
            tracing::debug!(conn_id = %conn_id, "outbound queue full or closed");
            self.drop_connection(conn_id);
        }
    }
}

pub(super) fn stamp_message(
    seq: u64,
    reply_to: Option<String>,
    payload: HostPayload,
) -> HostMessage {
    HostMessage {
        id: None,
        seq: Some(seq),
        reply_to,
        payload,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;

    use serde_json::Map;
    use spookery_engine::{testing, Reason};
    use tokio::sync::watch;

    use super::Host;
    use crate::connection::{self, ConnId, MessageReceiver};
    use crate::limits::{MISSED_MESSAGE_CAP, OUTBOUND_CAP_BYTES};
    use crate::protocol::{ClientMessage, ClientPayload, HostPayload, Role, ToolResult};

    fn call_status(host: &mut Host, gm_conn_id: ConnId) -> ToolResult {
        let status = ClientMessage {
            id: Some("1".to_string()),
            seq: None,
            reply_to: None,
            payload: ClientPayload {
                kind: "status".to_string(),
                args: Map::new(),
            },
        };
        host.handle_tool_call(gm_conn_id, status)
    }

    fn read_text(tool_result: &ToolResult, index: usize) -> &str {
        match &tool_result.messages[index].payload {
            HostPayload::Text { text } => text,
            other => panic!("not a text: {other:?}"),
        }
    }

    /// A host on a copy of the docks pack, with an `/mcp` GM claimed by `gm_conn_id`, and the
    /// receiving end of that GM's queue, which keeps its connection open.
    fn open_mcp_gm(label: &str, gm_conn_id: ConnId) -> (Host, MessageReceiver, PathBuf) {
        let pack = testing::copy_pack("docks", label);
        let (wake_timer_restart_tx, _) = watch::channel(0);
        let (reconnect_timer_tx, _) = std::sync::mpsc::channel();
        let mut host = Host::new(
            testing::resume(&pack),
            wake_timer_restart_tx,
            reconnect_timer_tx,
            Box::new(std::io::sink()),
        );
        let (messages_tx, messages_rx) = connection::open_queue();
        assert!(host.open(gm_conn_id, Role::Gm, true, messages_tx).is_ok());
        (host, messages_rx, pack)
    }

    /// A unit test of the `/mcp` GM's tool result, which holds the flag.
    #[test]
    fn a_quiet_mcp_gm_keeps_the_newest_messages_and_flags_the_gap() {
        let gm_conn_id = ConnId::new(&AtomicU64::new(1));
        let (mut host, _messages_rx, pack) = open_mcp_gm("quiet-mcp-gm", gm_conn_id);

        for index in 0..MISSED_MESSAGE_CAP + 2 {
            let text = index.to_string();
            host.notify(gm_conn_id, HostPayload::Text { text });
        }
        let count_capped_result = call_status(&mut host, gm_conn_id);
        assert!(count_capped_result.is_missed_truncated);
        assert_eq!(count_capped_result.messages.len(), MISSED_MESSAGE_CAP + 1);
        assert_eq!(read_text(&count_capped_result, 0), "2");
        assert!(matches!(
            count_capped_result.messages[MISSED_MESSAGE_CAP].payload,
            HostPayload::Status(_)
        ));

        for letter in ["a", "b"] {
            let text = letter.repeat(OUTBOUND_CAP_BYTES);
            host.notify(gm_conn_id, HostPayload::Text { text });
        }
        let byte_capped_result = call_status(&mut host, gm_conn_id);
        assert!(byte_capped_result.is_missed_truncated);
        assert_eq!(byte_capped_result.messages.len(), 2);
        assert!(read_text(&byte_capped_result, 0).starts_with('b'));

        let quiet_result = call_status(&mut host, gm_conn_id);
        assert!(!quiet_result.is_missed_truncated);
        assert!(matches!(
            quiet_result.messages.as_slice(),
            [message] if matches!(message.payload, HostPayload::Status(_))
        ));
        drop(host);
        let _ = std::fs::remove_dir_all(&pack);
    }

    #[test]
    fn a_call_without_the_gm_claim_leaves_the_gms_messages_for_its_next_call() {
        let next_conn_id = AtomicU64::new(1);
        let gm_conn_id = ConnId::new(&next_conn_id);
        let (mut host, _messages_rx, pack) = open_mcp_gm("stranger-mcp-call", gm_conn_id);
        for letter in ["a", "b"] {
            let text = letter.repeat(OUTBOUND_CAP_BYTES);
            host.notify(gm_conn_id, HostPayload::Text { text });
        }

        let stranger_result = call_status(&mut host, ConnId::new(&next_conn_id));
        assert!(!stranger_result.is_missed_truncated);
        assert_eq!(stranger_result.messages.len(), 1);
        assert_eq!(
            stranger_result.messages[0].payload,
            HostPayload::Refused(Reason::NotInSpec.into())
        );

        let gm_result = call_status(&mut host, gm_conn_id);
        assert!(gm_result.is_missed_truncated);
        assert_eq!(gm_result.messages.len(), 2);
        assert!(read_text(&gm_result, 0).starts_with('b'));
        drop(host);
        let _ = std::fs::remove_dir_all(&pack);
    }
}
