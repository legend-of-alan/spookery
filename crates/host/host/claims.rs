//! Who is connected and who holds a claim: the GM's and each player's, the messages a
//! claim keeps for a reconnect, the commands that take and release a PC's claim, and the GM's
//! `claim` that takes the GM claim back by its token.

use std::collections::VecDeque;

use serde_json::{Map, Value};
use spookery_engine::{self as engine, tape, ActorId, Presence, Reason};
use tokio::time;

use super::{perceive_view, try_parse_args, Host};
use crate::connection::{ConnId, Connection};
use crate::gm;
use crate::limits::{MISSED_MESSAGE_CAP, OUTBOUND_CAP_BYTES, PLAYER_CAP};
use crate::message_payload;
use crate::protocol::{
    ClaimArgs, HostMessage, HostPayload, Role, TokenClaimArgs, RECONNECT_WINDOW,
};

/// The one owner of who is connected and who holds a claim. Rounds and readers take
/// `build_presence()`.
#[derive(Default)]
pub(super) struct Claims {
    pub(super) connections: Vec<Connection>,
    /// The GM claim, while one is held.
    pub(super) gm_claim: Option<Claim>,
    /// Each held PC claim, oldest first. At most `PLAYER_CAP`, so a scan finds one.
    pub(super) pc_claims: Vec<Claim>,
}

impl Claims {
    /// The claimed PCs, sorted, so a round records the same `actors_present` bytes. A claim
    /// whose connection dropped is present until the host releases it.
    pub(super) fn build_presence(&self) -> Presence {
        let mut actors_present: Vec<ActorId> = self
            .pc_claims
            .iter()
            .map(|claim| claim.actor_id.clone())
            .collect();
        actors_present.sort();
        Presence {
            players: u32::try_from(actors_present.len()).unwrap_or(u32::MAX),
            actors_present,
        }
    }

    /// The connection that drives the GM claim, while one does.
    pub(super) fn gm_conn_id(&self) -> Option<ConnId> {
        self.gm_claim.as_ref().and_then(|claim| claim.conn_id)
    }

    /// The PC claim `conn_id` drives.
    pub(super) fn get_pc_claim(&self, conn_id: ConnId) -> Option<&Claim> {
        self.pc_claims
            .iter()
            .find(|claim| claim.conn_id == Some(conn_id))
    }

    /// The PC claim `conn_id` drives.
    pub(super) fn get_pc_claim_mut(&mut self, conn_id: ConnId) -> Option<&mut Claim> {
        self.pc_claims
            .iter_mut()
            .find(|claim| claim.conn_id == Some(conn_id))
    }

    /// The claim on the PC `actor_id`.
    pub(super) fn get_actor_claim_mut(&mut self, actor_id: &ActorId) -> Option<&mut Claim> {
        self.pc_claims
            .iter_mut()
            .find(|claim| claim.actor_id == *actor_id)
    }

    pub(super) fn get_connection(&self, conn_id: ConnId) -> Option<&Connection> {
        self.connections
            .iter()
            .find(|connection| connection.id == conn_id)
    }

    pub(super) fn get_connection_mut(&mut self, conn_id: ConnId) -> Option<&mut Connection> {
        self.connections
            .iter_mut()
            .find(|connection| connection.id == conn_id)
    }

    /// Drops the connection. Dropping it is its cancel.
    pub(super) fn take_connection(&mut self, conn_id: ConnId) -> Option<Connection> {
        let index = self
            .connections
            .iter()
            .position(|connection| connection.id == conn_id)?;
        Some(self.connections.remove(index))
    }
}

/// One player's hold on a PC, or the GM's hold on the GM role. It ends on `release`, or when its
/// connection stays gone past the reconnect window. A claim by its `token` takes it back, with
/// the messages it kept.
pub(super) struct Claim {
    token: String,
    /// The PC it holds. The GM claim holds no PC, and its `"gm"` is never read.
    pub(super) actor_id: ActorId,
    /// The connection that drives it, while one does.
    pub(super) conn_id: Option<ConnId>,
    /// When its latest connection dropped. `None` while a connection drives it.
    pub(super) dropped_at: Option<time::Instant>,
    /// The newest `MISSED_MESSAGE_CAP` messages sent to this claim, oldest first.
    kept: VecDeque<HostMessage>,
    /// The `seq` of the newest message dropped past `MISSED_MESSAGE_CAP`, or 0.
    last_lost_seq: u64,
    /// While an `/mcp` GM drives the GM claim: the messages sent it since its last tool call,
    /// oldest first, which its next call's result lists first. Empty on every other claim.
    messages_between_calls: Vec<HostMessage>,
    /// Older messages from between calls were dropped since the GM's last tool call.
    is_between_calls_truncated: bool,
}

impl Claim {
    fn new(actor_id: ActorId) -> Self {
        Self {
            token: uuid::Uuid::new_v4().simple().to_string(),
            actor_id,
            conn_id: None,
            dropped_at: None,
            kept: VecDeque::new(),
            last_lost_seq: 0,
            messages_between_calls: Vec::new(),
            is_between_calls_truncated: false,
        }
    }

    /// The GM claim under a new token, driven by `conn_id`.
    pub(super) fn new_gm(conn_id: ConnId) -> Self {
        Self {
            conn_id: Some(conn_id),
            ..Self::new(ActorId::from("gm"))
        }
    }

    pub(super) fn token(&self) -> &str {
        &self.token
    }

    /// Whether its connection has been gone for the reconnect window at `now`, judged by its
    /// latest drop.
    fn is_lapsed(&self, now: time::Instant) -> bool {
        self.dropped_at
            .is_some_and(|dropped_at| now.duration_since(dropped_at) >= RECONNECT_WINDOW)
    }

    /// Keeps `message` for the `/mcp` GM's next tool result, which keeps the newest
    /// `MISSED_MESSAGE_CAP` and drops the oldest while more than one totals over
    /// `OUTBOUND_CAP_BYTES`.
    pub(super) fn keep_between_calls(&mut self, message: HostMessage) {
        let messages = &mut self.messages_between_calls;
        messages.push(message);
        let message_bytes: Vec<usize> = messages
            .iter()
            .map(|message| message.to_text().len())
            .collect();
        let mut total_bytes: usize = message_bytes.iter().sum();
        let mut dropped_count = 0;
        while messages.len() - dropped_count > MISSED_MESSAGE_CAP
            || (messages.len() - dropped_count > 1 && total_bytes > OUTBOUND_CAP_BYTES)
        {
            total_bytes -= message_bytes[dropped_count];
            dropped_count += 1;
        }
        messages.drain(..dropped_count);
        if dropped_count > 0 {
            self.is_between_calls_truncated = true;
        }
    }

    /// The messages kept for the `/mcp` GM's next tool result, and whether older ones were
    /// dropped. Both are cleared after.
    pub(super) fn take_messages_between_calls(&mut self) -> (Vec<HostMessage>, bool) {
        (
            std::mem::take(&mut self.messages_between_calls),
            std::mem::take(&mut self.is_between_calls_truncated),
        )
    }

    /// Keeps `message` for a reconnect, unless it is a view or answers the player's own
    /// command. The oldest is dropped past `MISSED_MESSAGE_CAP`.
    pub(super) fn keep(&mut self, message: &HostMessage) {
        if message.reply_to.is_some() || matches!(message.payload, HostPayload::ActorView(_)) {
            return;
        }
        if self.kept.len() == MISSED_MESSAGE_CAP {
            if let Some(lost) = self.kept.pop_front() {
                self.last_lost_seq = lost.seq.unwrap_or(self.last_lost_seq);
            }
        }
        self.kept.push_back(message.clone());
    }

    /// The kept messages after `last_seq`, and whether any were dropped past `MISSED_MESSAGE_CAP`.
    fn list_messages_after(&self, last_seq: u64) -> (Vec<HostMessage>, bool) {
        let missed_messages = self
            .kept
            .iter()
            .filter(|message| message.seq.is_some_and(|seq| seq > last_seq))
            .cloned()
            .collect();
        (missed_messages, last_seq < self.last_lost_seq)
    }
}

impl Host {
    /// A claim takes a free PC, or by its token takes back one this player held. The reply
    /// is `claimed`, then a view. On success the claim moves to this connection, so any
    /// connection that held it lets go.
    pub(super) fn claim(&mut self, conn_id: ConnId, id: Option<String>, args: &Map<String, Value>) {
        let claim_args = try_parse_args::<ClaimArgs>(args)
            .filter(|_| self.claims.get_pc_claim(conn_id).is_none());
        let fresh = matches!(claim_args, Some(ClaimArgs::Actor { .. }));
        let taken = match claim_args {
            Some(ClaimArgs::Actor { actor_id }) => self.claim_free_pc(&actor_id),
            Some(ClaimArgs::Token(TokenClaimArgs { token, last_seq })) => {
                self.claim_by_token(&token, last_seq)
            }
            None => Err(Reason::Schema),
        };
        let (token, actor_id, claim_reply) = match taken {
            Ok(taken) => taken,
            Err(code) => return self.reply(conn_id, id, HostPayload::Refused(code.into())),
        };
        let view = match perceive_view(&self.session, &self.claims.build_presence(), &actor_id) {
            Ok(view) => view,
            Err(code) => {
                if fresh {
                    self.claims.pc_claims.retain(|claim| claim.token != token);
                }
                return self.reply(conn_id, id, HostPayload::Refused(code.into()));
            }
        };
        self.reply(conn_id, id, claim_reply);
        tracing::info!(conn_id = %conn_id, actor_id = %actor_id, by_token = !fresh, "PC claimed");
        if let Some(claim) = self.claims.get_actor_claim_mut(&actor_id) {
            claim.conn_id = Some(conn_id);
            claim.dropped_at = None;
        }
        self.notify(conn_id, view);
        if fresh {
            self.announce_presence();
        }
    }

    /// A new claim on a free PC, named by id or name, under a new token, with the speech this PC
    /// heard before.
    fn claim_free_pc(&mut self, text: &str) -> Result<(String, ActorId, HostPayload), Reason> {
        let presence = self.claims.build_presence();
        if presence.actors_present.len() >= PLAYER_CAP {
            return Err(Reason::SessionFull);
        }
        let actor_id = self.session.resolve_pc(text)?.ok_or(Reason::Schema)?;
        if presence.actors_present.contains(&actor_id) {
            return Err(Reason::PcTaken);
        }
        let scrollback = self.session.read_player_scrollback(&actor_id)?;
        let claim = Claim::new(actor_id.clone());
        let claim_reply = build_claim_reply(self.session.world(), &claim, &scrollback, 0);
        let token = claim.token.clone();
        self.claims.pc_claims.push(claim);
        Ok((token, actor_id, claim_reply))
    }

    /// The held claim `token` names, with what was sent to it after `last_seq`.
    fn claim_by_token(
        &mut self,
        token: &str,
        last_seq: u64,
    ) -> Result<(String, ActorId, HostPayload), Reason> {
        let claim = self
            .claims
            .pc_claims
            .iter()
            .find(|claim| claim.token == token)
            .ok_or(Reason::UnknownId)?;
        let claim_reply = build_claim_reply(self.session.world(), claim, &[], last_seq);
        Ok((token.to_string(), claim.actor_id.clone(), claim_reply))
    }

    pub(super) fn release_claim(&mut self, conn_id: ConnId, id: Option<String>) {
        if let Some(claim) = self.claims.get_pc_claim(conn_id) {
            tracing::info!(conn_id = %conn_id, actor_id = %claim.actor_id, "PC released");
        }
        self.claims
            .pc_claims
            .retain(|claim| claim.conn_id != Some(conn_id));
        self.reply(conn_id, id, HostPayload::Released);
        self.announce_presence();
    }

    /// Releases each claim whose connection has been gone for the reconnect window, judged by
    /// its latest drop, the GM claim included, and announces presence once if it released a
    /// PC's. Releasing the GM claim closes the GM connections that opened while it was away.
    pub(super) fn release_lapsed_claims(&mut self) {
        let now = time::Instant::now();
        if self
            .claims
            .gm_claim
            .as_ref()
            .is_some_and(|claim| claim.is_lapsed(now))
        {
            tracing::info!("GM claim released after its connection was gone");
            self.release_gm();
            self.close_gm_connections_except(None);
        }
        let claim_count = self.claims.pc_claims.len();
        self.claims.pc_claims.retain(|claim| {
            let is_lapsed = claim.is_lapsed(now);
            if is_lapsed {
                tracing::info!(actor_id = %claim.actor_id, "PC released after its connection was gone");
            }
            !is_lapsed
        });
        if self.claims.pc_claims.len() < claim_count {
            self.announce_presence();
        }
    }

    /// Closes every GM connection but `kept_conn_id`.
    fn close_gm_connections_except(&mut self, kept_conn_id: Option<ConnId>) {
        let gm_conn_ids: Vec<ConnId> = (self.claims.connections.iter())
            .filter(|connection| connection.role == Role::Gm && Some(connection.id) != kept_conn_id)
            .map(|connection| connection.id)
            .collect();
        for gm_conn_id in gm_conn_ids {
            self.drop_connection(gm_conn_id);
        }
    }

    /// The GM's `claim` takes the GM claim back by its token onto this connection, and closes
    /// every other GM connection. The reply is `status`, after the messages that waited for an
    /// `/mcp` GM's next tool result and then the `say` and `round` messages kept past
    /// `last_seq`. `claim` with `actor`, or from the connection that drives the GM claim, is
    /// `SCHEMA`.
    pub(super) fn claim_gm_by_token(
        &mut self,
        conn_id: ConnId,
        id: Option<String>,
        args: &Map<String, Value>,
    ) {
        let token_args = try_parse_args::<TokenClaimArgs>(args)
            .filter(|_| self.claims.gm_conn_id() != Some(conn_id));
        let Some(TokenClaimArgs { token, last_seq }) = token_args else {
            return self.reply(conn_id, id, HostPayload::Refused(Reason::Schema.into()));
        };
        let Some(claim) = (self.claims.gm_claim.as_mut()).filter(|claim| claim.token == token)
        else {
            return self.reply(conn_id, id, HostPayload::Refused(Reason::UnknownId.into()));
        };
        claim.conn_id = Some(conn_id);
        claim.dropped_at = None;
        let (mut missed_messages, mut is_missed_truncated) = claim.take_messages_between_calls();
        let (kept_messages, is_kept_truncated) = claim.list_messages_after(last_seq);
        missed_messages.extend(kept_messages);
        is_missed_truncated |= is_kept_truncated;
        tracing::info!(conn_id = %conn_id, "GM claim taken back by token");
        self.close_gm_connections_except(Some(conn_id));
        for message in missed_messages {
            self.send(conn_id, message);
        }
        if let Some((_, tool_result)) =
            (self.tool_call.as_mut()).filter(|(tool_call_conn_id, _)| *tool_call_conn_id == conn_id)
        {
            tool_result.is_missed_truncated |= is_missed_truncated;
        }
        let presence = self.claims.build_presence();
        let mut reply = gm::read_status(&mut self.session, &presence);
        if let HostPayload::Status(status) = &mut reply {
            status.is_missed_truncated = is_missed_truncated;
        }
        self.reply(conn_id, id, reply);
    }
}

/// The reply to a claim: the PC, its token, the round and tick of `world`, `scrollback`, and the
/// messages `claim` kept after `last_seq`.
fn build_claim_reply(
    world: &engine::ecs::World<engine::Save>,
    claim: &Claim,
    scrollback: &[tape::Line],
    last_seq: u64,
) -> HostPayload {
    let (missed_messages, is_missed_truncated) = claim.list_messages_after(last_seq);
    HostPayload::Claimed {
        actor_id: claim.actor_id.to_string(),
        token: claim.token.clone(),
        round_index: world.round_index,
        world_time: world.world_time,
        scrollback: scrollback
            .iter()
            .map(|speech| message_payload::build_speech(speech, false))
            .collect(),
        missed_messages,
        is_missed_truncated,
    }
}
