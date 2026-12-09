//! How the host sends: every message but a hello takes the next `seq` from the host's one
//! counter, a PC's claim keeps a copy for a reconnect, and the message goes to its connection,
//! or to the MCP tool call's result.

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
        speech: &tape::Record,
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
        if let Some(gm_conn_id) = self.claims.gm_conn_id {
            let payload = HostPayload::Say(message_payload::build_speech(speech, true));
            self.send(
                gm_conn_id,
                stamp_message(seq, reply_to(gm_conn_id), payload),
            );
        }
        for (actor_id, conn_id) in recipients {
            let payload = HostPayload::Say(message_payload::build_speech(speech, false));
            let message = stamp_message(seq, conn_id.and_then(reply_to), payload);
            self.send_to_pc(&actor_id, message);
        }
    }

    /// Tells the GM who is present now, and the host.
    pub(super) fn announce_presence(&mut self) {
        if let Some(gm_conn_id) = self.claims.gm_conn_id {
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
            self.send(gm_conn_id, stamp_message(seq, None, payload));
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
            .get_claim(conn_id)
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

    /// A message to an MCP tool call's connection goes in that call's result. A full or
    /// closed queue drops that connection. The host does not wait.
    pub(super) fn send(&mut self, conn_id: ConnId, message: HostMessage) {
        if let Some((_, messages)) = self
            .tool_call
            .as_mut()
            .filter(|(tool_call_conn_id, _)| *tool_call_conn_id == conn_id)
        {
            return messages.push(message);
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
