//! Who is connected and who holds a claim: the GM's and each player's, the messages a
//! claim keeps for a reconnect, and the commands that take and release a PC's claim.

use std::collections::VecDeque;

use serde_json::{Map, Value};
use spookery_engine::{self as engine, tape, ActorId, Presence, Reason};

use super::{build_resume_and_view, try_parse_args, Host};
use crate::connection::{ConnId, Connection};
use crate::limits::MISSED_MESSAGE_CAP;
use crate::message_body;
use crate::protocol::{ClaimArgs, ServerBody, ServerMessage};

/// The host's cap. A pack may define more PCs than this.
const MAX_PLAYERS: usize = 3;

/// The one owner of who is connected and who holds a claim. Rounds and readers take
/// `build_presence()`.
#[derive(Default)]
pub(super) struct Claims {
    pub(super) connections: Vec<Connection>,
    /// The connection that holds the GM claim.
    pub(super) gm_conn_id: Option<ConnId>,
    /// Each held claim, oldest first. At most three, so a scan finds one.
    pub(super) pc_claims: Vec<Claim>,
}

impl Claims {
    /// The claimed PCs, sorted, so a round records the same `actors_present` bytes. A claim
    /// whose connection dropped is still present.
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

    /// The claim `conn_id` drives.
    pub(super) fn get_claim(&self, conn_id: ConnId) -> Option<&Claim> {
        self.pc_claims
            .iter()
            .find(|claim| claim.conn_id == Some(conn_id))
    }

    pub(super) fn get_claim_mut(&mut self, conn_id: ConnId) -> Option<&mut Claim> {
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

    /// Drops the connection. Dropping it is its cancel.
    pub(super) fn take_connection(&mut self, conn_id: ConnId) -> Option<Connection> {
        let index = self
            .connections
            .iter()
            .position(|connection| connection.id == conn_id)?;
        Some(self.connections.remove(index))
    }
}

/// One player's hold on a PC. It outlives its connection and ends only on `release`. A
/// claim by its `token` takes it back, with the messages it kept.
pub(super) struct Claim {
    token: String,
    pub(super) actor_id: ActorId,
    /// The connection that drives it, while one does.
    pub(super) conn_id: Option<ConnId>,
    /// The newest `MISSED_MESSAGE_CAP` messages sent to this claim, oldest first.
    kept: VecDeque<ServerMessage>,
    /// The `seq` of the newest message dropped past `MISSED_MESSAGE_CAP`, or 0.
    last_lost_seq: u64,
}

impl Claim {
    fn new(token: String, actor_id: ActorId) -> Self {
        Self {
            token,
            actor_id,
            conn_id: None,
            kept: VecDeque::new(),
            last_lost_seq: 0,
        }
    }

    /// Keeps `message` for a reconnect. The oldest is dropped past `MISSED_MESSAGE_CAP`.
    pub(super) fn keep(&mut self, message: &ServerMessage) {
        if self.kept.len() == MISSED_MESSAGE_CAP {
            if let Some(lost) = self.kept.pop_front() {
                self.last_lost_seq = lost.seq.unwrap_or(self.last_lost_seq);
            }
        }
        self.kept.push_back(message.clone());
    }

    /// The kept messages after `last_seq`, and whether any were dropped past `MISSED_MESSAGE_CAP`.
    fn list_messages_after(&self, last_seq: u64) -> (Vec<ServerMessage>, bool) {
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
    /// is `claimed`, then a resume and a view.
    pub(super) fn claim(&mut self, conn_id: ConnId, id: Option<String>, args: &Map<String, Value>) {
        let claim_args =
            try_parse_args::<ClaimArgs>(args).filter(|_| self.claims.get_claim(conn_id).is_none());
        let fresh = matches!(claim_args, Some(ClaimArgs::Actor { .. }));
        let taken = match claim_args {
            Some(ClaimArgs::Actor { actor_id }) => self.claim_free_pc(&actor_id),
            Some(ClaimArgs::Token { token, last_seq }) => self.claim_by_token(&token, last_seq),
            None => Err(Reason::Schema),
        };
        let (token, actor_id, claim_reply) = match taken {
            Ok(taken) => taken,
            Err(code) => return self.reply(conn_id, id, ServerBody::Refused(code.into())),
        };
        let [resume, view] =
            match build_resume_and_view(&self.session, &self.claims.build_presence(), &actor_id) {
                Ok(bodies) => bodies,
                Err(code) => {
                    if fresh {
                        self.claims.pc_claims.retain(|claim| claim.token != token);
                    }
                    return self.reply(conn_id, id, ServerBody::Refused(code.into()));
                }
            };
        self.reply(conn_id, id, claim_reply);
        tracing::info!(conn_id = %conn_id, actor_id = %actor_id, by_token = !fresh, "PC claimed");
        if let Some(claim) = self.claims.get_actor_claim_mut(&actor_id) {
            claim.conn_id = Some(conn_id);
        }
        self.notify(conn_id, resume);
        self.notify(conn_id, view);
        if fresh {
            self.announce_presence();
        }
    }

    /// A new claim on a free PC, named by id or name, under a new token, with the speech this PC
    /// heard before.
    fn claim_free_pc(&mut self, text: &str) -> Result<(String, ActorId, ServerBody), Reason> {
        let presence = self.claims.build_presence();
        if presence.actors_present.len() >= MAX_PLAYERS {
            return Err(Reason::SessionFull);
        }
        let actor_id = self.session.resolve_pc(text)?.ok_or(Reason::Schema)?;
        if presence.actors_present.contains(&actor_id) {
            return Err(Reason::PcTaken);
        }
        let scrollback = self.session.read_player_scrollback(&actor_id)?;
        let claim = Claim::new(uuid::Uuid::new_v4().simple().to_string(), actor_id.clone());
        let claim_reply = build_claim_reply(self.session.world(), &claim, &scrollback, 0);
        let token = claim.token.clone();
        self.claims.pc_claims.push(claim);
        Ok((token, actor_id, claim_reply))
    }

    /// The held claim `token` names, with what was sent to it after `last_seq`. A connection
    /// that still drives it lets go.
    fn claim_by_token(
        &mut self,
        token: &str,
        last_seq: u64,
    ) -> Result<(String, ActorId, ServerBody), Reason> {
        let claim = self
            .claims
            .pc_claims
            .iter_mut()
            .find(|claim| claim.token == token)
            .ok_or(Reason::UnknownId)?;
        claim.conn_id = None;
        let claim_reply = build_claim_reply(self.session.world(), claim, &[], last_seq);
        Ok((token.to_string(), claim.actor_id.clone(), claim_reply))
    }

    pub(super) fn release_claim(&mut self, conn_id: ConnId, id: Option<String>) {
        if let Some(claim) = self.claims.get_claim(conn_id) {
            tracing::info!(conn_id = %conn_id, actor_id = %claim.actor_id, "PC released");
        }
        self.claims
            .pc_claims
            .retain(|claim| claim.conn_id != Some(conn_id));
        self.reply(conn_id, id, ServerBody::Released);
        self.announce_presence();
    }
}

/// The reply to a claim: the PC, its token, the round and tick of `world`, `scrollback`, and the
/// messages `claim` kept after `last_seq`.
fn build_claim_reply(
    world: &engine::ecs::World<engine::Save>,
    claim: &Claim,
    scrollback: &[tape::Record],
    last_seq: u64,
) -> ServerBody {
    let (missed_messages, is_missed_truncated) = claim.list_messages_after(last_seq);
    ServerBody::Claimed {
        actor_id: claim.actor_id.to_string(),
        token: claim.token.clone(),
        round_index: world.round_index,
        world_time: world.world_time,
        scrollback: scrollback
            .iter()
            .map(|speech| message_body::build_speech(speech, false))
            .collect(),
        missed_messages,
        is_missed_truncated,
    }
}
