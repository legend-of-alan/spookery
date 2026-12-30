//! Who is connected and who holds a claim: the GM's and each player's, the messages a
//! claim keeps for a reconnect, the commands that take and release a PC's claim, and the GM's
//! `claim` that takes the GM claim back by its token.

use std::collections::VecDeque;

use serde::Serialize;
use serde_json::{Map, Value};
use spookery_engine::{self as engine, tape, ActorId, Presence, Reason};
use tokio::time;

use super::{perceive_view, try_parse_args, Host};
use crate::connection::{ConnId, Connection};
use crate::gm;
use crate::limits::{MISSED_MESSAGE_CAP, PLAYER_CAP, RECONNECT_CAP_BYTES};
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

    /// The PC held by the claim `token` names.
    fn get_actor_id_by_token(&self, token: &str) -> Option<ActorId> {
        self.pc_claims
            .iter()
            .find(|claim| claim.token == token)
            .map(|claim| claim.actor_id.clone())
    }

    /// The claim on the PC `actor_id`.
    pub(super) fn get_actor_claim_mut(&mut self, actor_id: &ActorId) -> Option<&mut Claim> {
        self.pc_claims
            .iter_mut()
            .find(|claim| claim.actor_id == *actor_id)
    }

    fn remove_actor_claim(&mut self, actor_id: &ActorId) {
        self.pc_claims.retain(|claim| claim.actor_id != *actor_id);
    }

    pub(super) fn get_connection(&self, conn_id: ConnId) -> Option<&Connection> {
        self.connections
            .iter()
            .find(|connection| connection.id == conn_id)
    }

    /// The earliest reconnect deadline of the claims whose connection is gone.
    pub(super) fn find_next_reconnect_deadline(&self) -> Option<time::Instant> {
        (self.gm_claim.iter().chain(&self.pc_claims))
            .filter_map(Claim::reconnect_deadline)
            .min()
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
    kept_messages: VecDeque<HostMessage>,
    /// The `seq` of the newest message dropped past `MISSED_MESSAGE_CAP`, or 0.
    last_lost_seq: u64,
}

impl Claim {
    fn new(actor_id: ActorId) -> Self {
        Self {
            token: uuid::Uuid::new_v4().simple().to_string(),
            actor_id,
            conn_id: None,
            dropped_at: None,
            kept_messages: VecDeque::new(),
            last_lost_seq: 0,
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

    /// When the reconnect window after its latest drop ends. `None` while a connection drives it.
    fn reconnect_deadline(&self) -> Option<time::Instant> {
        self.dropped_at
            .map(|dropped_at| dropped_at + RECONNECT_WINDOW)
    }

    fn is_lapsed(&self, now: time::Instant) -> bool {
        self.reconnect_deadline()
            .is_some_and(|deadline| deadline <= now)
    }

    /// Keeps `message` for a reconnect, unless it is a view or answers the player's own
    /// command. The oldest is dropped past `MISSED_MESSAGE_CAP`.
    pub(super) fn keep(&mut self, message: &HostMessage) {
        if message.reply_to.is_some() || matches!(message.payload, HostPayload::ActorView(_)) {
            return;
        }
        if self.kept_messages.len() == MISSED_MESSAGE_CAP {
            if let Some(lost) = self.kept_messages.pop_front() {
                self.last_lost_seq = lost.seq.unwrap_or(self.last_lost_seq);
            }
        }
        self.kept_messages.push_back(message.clone());
    }

    /// The newest kept messages after `last_seq` that fit in `RECONNECT_CAP_BYTES` with
    /// the payload sent after them, oldest first. Also whether any message after `last_seq` was
    /// dropped or left out.
    fn list_messages_after(
        &self,
        last_seq: u64,
        view_or_status: &HostPayload,
    ) -> (Vec<HostMessage>, bool) {
        let newest_first = (self.kept_messages.iter().rev())
            .take_while(|message| message.seq.is_some_and(|seq| seq > last_seq))
            .cloned();
        let (missed_messages, is_any_left_out) = take_newest_that_fit(newest_first, view_or_status);
        let is_missed_truncated = is_any_left_out || last_seq < self.last_lost_seq;
        (missed_messages, is_missed_truncated)
    }
}

/// The entries of `newest_first` that fit in `RECONNECT_CAP_BYTES` with the payload sent after
/// them, returned oldest first. Also whether any was left out.
fn take_newest_that_fit<T: Serialize>(
    newest_first: impl Iterator<Item = T>,
    view_or_status: &HostPayload,
) -> (Vec<T>, bool) {
    let mut total_bytes = count_json_bytes(view_or_status);
    let mut fitting_entries = VecDeque::new();
    for entry in newest_first {
        total_bytes += count_json_bytes(&entry) + ",".len();
        if total_bytes > RECONNECT_CAP_BYTES {
            return (fitting_entries.into(), true);
        }
        fitting_entries.push_front(entry);
    }
    (fitting_entries.into(), false)
}

fn count_json_bytes(value: &impl Serialize) -> usize {
    serde_json::to_string(value)
        .expect("a wire type always serializes")
        .len()
}

impl Host {
    /// A claim takes a free PC, or by its token takes back one this player held. The reply
    /// is `claimed`, then a view. On success the claim moves to this connection, so any
    /// connection that held it lets go. When the reply cannot be queued, this
    /// connection is dropped, a free PC stays free and a claim named by its token stays as it was.
    pub(super) fn claim(&mut self, conn_id: ConnId, id: Option<String>, args: &Map<String, Value>) {
        let claim_args = try_parse_args::<ClaimArgs>(args)
            .filter(|_| self.claims.get_pc_claim(conn_id).is_none());
        let is_new_claim = matches!(claim_args, Some(ClaimArgs::Actor { .. }));
        let claimed_pc = match claim_args {
            Some(ClaimArgs::Actor { actor_id }) => self
                .claim_free_pc(&actor_id)
                .map(|(actor_id, scrollback)| (actor_id, scrollback, 0)),
            Some(ClaimArgs::Token(TokenClaimArgs { token, last_seq })) => self
                .claims
                .get_actor_id_by_token(&token)
                .map(|actor_id| (actor_id, Vec::new(), last_seq))
                .ok_or(Reason::UnknownId),
            None => Err(Reason::Schema),
        };
        let (actor_id, scrollback, last_seq) = match claimed_pc {
            Ok(claimed_pc) => claimed_pc,
            Err(code) => return self.reply(conn_id, id, HostPayload::Refused(code.into())),
        };
        let view = match perceive_view(&self.session, &self.claims.build_presence(), &actor_id) {
            Ok(view) => view,
            Err(code) => {
                if is_new_claim {
                    self.claims.remove_actor_claim(&actor_id);
                }
                return self.reply(conn_id, id, HostPayload::Refused(code.into()));
            }
        };
        let claim = (self.claims.get_actor_claim_mut(&actor_id)).expect("a claimed PC has a claim");
        let world = self.session.world();
        let claim_reply = build_claim_reply(world, claim, &scrollback, last_seq, &view);
        self.reply(conn_id, id, claim_reply);
        if self.claims.get_connection(conn_id).is_none() {
            if is_new_claim {
                self.claims.remove_actor_claim(&actor_id);
            }
            return;
        }
        tracing::info!(conn_id = %conn_id, actor_id = %actor_id, by_token = !is_new_claim, "PC claimed");
        if let Some(claim) = self.claims.get_actor_claim_mut(&actor_id) {
            claim.conn_id = Some(conn_id);
            claim.dropped_at = None;
        }
        self.notify_pc(&actor_id, view);
        if is_new_claim {
            self.announce_presence();
        }
    }

    /// Opens a claim on a free PC under a new token. Returns the PC and the
    /// speech it heard before.
    fn claim_free_pc(&mut self, id_or_name: &str) -> Result<(ActorId, Vec<tape::Line>), Reason> {
        let presence = self.claims.build_presence();
        if presence.actors_present.len() >= PLAYER_CAP {
            return Err(Reason::SessionFull);
        }
        let actor_id = self.session.resolve_pc(id_or_name)?.ok_or(Reason::Schema)?;
        if presence.actors_present.contains(&actor_id) {
            return Err(Reason::PcTaken);
        }
        let scrollback = self.session.read_player_scrollback(&actor_id)?;
        self.claims.pc_claims.push(Claim::new(actor_id.clone()));
        Ok((actor_id, scrollback))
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
    /// every other GM connection. The reply is `status`, after the newest `say` and `round`
    /// messages past `last_seq`. `claim` with `actor`, or from the connection that drives the GM
    /// claim, is `SCHEMA`.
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
        let presence = self.claims.build_presence();
        let Some(claim) = (self.claims.gm_claim.as_mut()).filter(|claim| claim.token == token)
        else {
            return self.reply(conn_id, id, HostPayload::Refused(Reason::UnknownId.into()));
        };
        claim.conn_id = Some(conn_id);
        claim.dropped_at = None;
        let mut reply = gm::read_status(&mut self.session, &presence);
        let (missed_messages, is_missed_truncated) = claim.list_messages_after(last_seq, &reply);
        tracing::info!(conn_id = %conn_id, "GM claim taken back by token");
        self.close_gm_connections_except(Some(conn_id));
        for message in missed_messages {
            self.send(conn_id, &message);
        }
        if let HostPayload::Status(status) = &mut reply {
            status.is_missed_truncated = is_missed_truncated;
        }
        self.reply(conn_id, id, reply);
    }
}

/// The reply to a claim: the PC, its token, the round and tick of `world`, the newest lines of
/// `scrollback` and the newest messages after `last_seq`, each cut to what fits with the `view`
/// sent after it.
fn build_claim_reply(
    world: &engine::ecs::World<engine::Save>,
    claim: &Claim,
    scrollback: &[tape::Line],
    last_seq: u64,
    view: &HostPayload,
) -> HostPayload {
    let (missed_messages, is_missed_truncated) = claim.list_messages_after(last_seq, view);
    let newest_speech_first =
        (scrollback.iter().rev()).map(|tape_line| message_payload::build_speech(tape_line, false));
    let (scrollback, _) = take_newest_that_fit(newest_speech_first, view);
    HostPayload::Claimed {
        actor_id: claim.actor_id.to_string(),
        token: claim.token.clone(),
        round_index: world.round_index,
        world_time: world.world_time,
        scrollback,
        missed_messages,
        is_missed_truncated,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;

    use serde_json::{json, Value};
    use spookery_engine::testing;
    use tokio::sync::{mpsc, oneshot};

    use crate::connection::{self, ConnId, MessageReceiver};
    use crate::host::{self, Host, Request};
    use crate::protocol::{ClientMessage, Role, RECONNECT_WINDOW};

    /// Dropping the receiver closes the connection's outbound queue.
    fn open_player_connection(
        host: &mut Host,
        next_conn_id: &AtomicU64,
    ) -> (ConnId, MessageReceiver) {
        let conn_id = ConnId::new(next_conn_id);
        let (messages_tx, messages_rx) = connection::open_queue();
        assert!(host.open(conn_id, Role::Pc, messages_tx).is_ok());
        (conn_id, messages_rx)
    }

    fn build_claim_message(args: &Value) -> ClientMessage {
        let message = json!({ "id": "claim", "payload": { "kind": "claim", "args": args } });
        serde_json::from_value(message).unwrap()
    }

    fn send_claim(host: &mut Host, conn_id: ConnId, args: &Value) {
        host.handle_message(conn_id, Ok(build_claim_message(args)));
    }

    /// The payload that answers the claim, once the connection has dropped.
    async fn read_claim_reply(messages_rx: MessageReceiver) -> Value {
        let mut messages: Vec<Value> = Vec::new();
        let sink = async |text: String| {
            messages.push(serde_json::from_str(&text).unwrap());
            true
        };
        connection::write_messages(sink, messages_rx).await;
        let reply = messages
            .iter_mut()
            .find(|message| message["reply_to"] == "claim")
            .expect("a reply to the claim");
        reply["payload"].take()
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_claim_whose_reply_is_not_queued_leaves_the_pc_free_and_idle_rounds_running() {
        let pack = testing::copy_pack("docks", "unsent-claim");
        let mut host = host::build_for_test(&pack);
        let next_conn_id = AtomicU64::new(1);

        let (closed_queue_conn_id, messages_rx) = open_player_connection(&mut host, &next_conn_id);
        drop(messages_rx);
        send_claim(
            &mut host,
            closed_queue_conn_id,
            &json!({ "actor": "rowan" }),
        );

        let round_index = host.session.world().round_index;
        host.run_due_rounds().unwrap();
        assert!(host.session.world().round_index > round_index);

        let (conn_id, messages_rx) = open_player_connection(&mut host, &next_conn_id);
        send_claim(&mut host, conn_id, &json!({ "actor": "rowan" }));
        drop(host);
        assert_eq!(read_claim_reply(messages_rx).await["kind"], "claimed");
        let _ = fs::remove_dir_all(&pack);
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_claim_whose_reply_is_not_queued_keeps_the_earlier_reconnect_window() {
        let pack = testing::copy_pack("docks", "unsent-token-claim");
        let mut host = host::build_for_test(&pack);
        let next_conn_id = AtomicU64::new(1);

        let (dropped_conn_id, messages_rx) = open_player_connection(&mut host, &next_conn_id);
        send_claim(&mut host, dropped_conn_id, &json!({ "actor": "rowan" }));
        host.drop_connection(dropped_conn_id);
        let token = read_claim_reply(messages_rx).await["token"].take();

        tokio::time::sleep(RECONNECT_WINDOW / 2).await;
        let (closed_queue_conn_id, messages_rx) = open_player_connection(&mut host, &next_conn_id);
        drop(messages_rx);
        let token_args = json!({ "token": token, "last_seq": 0 });
        send_claim(&mut host, closed_queue_conn_id, &token_args);

        let (other_conn_id, messages_rx) = open_player_connection(&mut host, &next_conn_id);
        send_claim(&mut host, other_conn_id, &json!({ "actor": "rowan" }));
        host.drop_connection(other_conn_id);
        assert_eq!(read_claim_reply(messages_rx).await["code"], "PC_TAKEN");

        tokio::time::sleep(RECONNECT_WINDOW / 2 + Duration::from_secs(1)).await;
        host.release_lapsed_claims();

        let (conn_id, messages_rx) = open_player_connection(&mut host, &next_conn_id);
        send_claim(&mut host, conn_id, &json!({ "actor": "rowan" }));
        drop(host);
        assert_eq!(read_claim_reply(messages_rx).await["kind"], "claimed");
        let _ = fs::remove_dir_all(&pack);
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_claim_queued_before_the_host_wakes_past_the_reconnect_window_is_refused() {
        let pack = testing::copy_pack("docks", "late-token-claim");
        let host_pack = pack.clone();
        let host_task = tokio::task::spawn_blocking(move || {
            let runtime = tokio::runtime::Handle::current();
            let mut host = host::build_for_test(&host_pack);
            let next_conn_id = AtomicU64::new(1);
            let (dropped_conn_id, messages_rx) = open_player_connection(&mut host, &next_conn_id);
            send_claim(&mut host, dropped_conn_id, &json!({ "actor": "rowan" }));
            host.drop_connection(dropped_conn_id);
            let token = runtime.block_on(read_claim_reply(messages_rx))["token"].take();
            runtime.block_on(tokio::time::advance(RECONNECT_WINDOW));

            let (conn_id, messages_rx) = open_player_connection(&mut host, &next_conn_id);
            let (requests_tx, requests_rx) = mpsc::unbounded_channel();
            let claim_request = Request::Message {
                conn_id,
                message: Ok(build_claim_message(
                    &json!({ "token": token, "last_seq": 0 }),
                )),
                reply: oneshot::channel().0,
            };
            assert!(requests_tx.send(claim_request).is_ok());
            assert!(requests_tx.send(Request::Stop).is_ok());
            host.run(requests_rx).unwrap();
            messages_rx
        });
        let messages_rx = host_task.await.unwrap();
        assert_eq!(read_claim_reply(messages_rx).await["code"], "UNKNOWN_ID");
        let _ = fs::remove_dir_all(&pack);
    }
}
