//! Who is connected and who holds a claim: the GM's and each player's, and the messages a
//! claim keeps for a reconnect.

use std::collections::VecDeque;

use spookery_engine::{ActorId, Presence};

use super::connection::{ConnId, Connection};
use super::limits::MISSED_MESSAGE_CAP;
use crate::protocol::ServerMessage;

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
    pub(super) token: String,
    pub(super) actor_id: ActorId,
    /// The connection that drives it, while one does.
    pub(super) conn_id: Option<ConnId>,
    /// The newest `MISSED_MESSAGE_CAP` messages sent to this claim, oldest first.
    kept: VecDeque<ServerMessage>,
    /// The `seq` of the newest message dropped past `MISSED_MESSAGE_CAP`, or 0.
    last_lost_seq: u64,
}

impl Claim {
    pub(super) fn new(token: String, actor_id: ActorId) -> Self {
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
    pub(super) fn list_messages_after(&self, last_seq: u64) -> (Vec<ServerMessage>, bool) {
        let missed_messages = self
            .kept
            .iter()
            .filter(|message| message.seq.is_some_and(|seq| seq > last_seq))
            .cloned()
            .collect();
        (missed_messages, last_seq < self.last_lost_seq)
    }
}
