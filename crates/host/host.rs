//! The host, the one owner of the session and its claims: connections, commands, say and rounds.
//! Every message it sends but a login takes the next `seq` from its one counter.

mod claims;
mod dispatch;
mod player;
mod verification;

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use spookery_engine::round::Output;
use spookery_engine::{startup, ActorId, Presence, Reason, Source};
use tokio::sync::oneshot;

use super::connection::{ConnId, Connection, MessageSender};
use super::gm::{self, Reply};
use super::heartbeat::{Heartbeat, Pace};
use super::message_payload;
use super::Error;
use crate::protocol::{
    parse_args, AssetBundle, ClientMessage, ClientPayload, HostMessage, HostPayload, Role,
    COMMANDS, RECONNECT_WINDOW, VERSION,
};
use claims::{Claim, Claims};

/// The host clock's seconds since the Unix epoch, the one read of the host's clock. A clock set
/// before the epoch reads as 0.
pub fn read_clock_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Sent from the game port, the heartbeat and a claim's reconnect timer to the host thread.
pub(super) enum Request {
    /// A new connection for `role`. A GM connection takes the GM claim when it is free.
    Open {
        conn_id: ConnId,
        role: Role,
        messages_tx: MessageSender,
        reply: oneshot::Sender<Result<(), Box<HostMessage>>>,
    },
    /// One client message, or why the game port could not read it.
    Message {
        conn_id: ConnId,
        message: Result<ClientMessage, MessageRefusal>,
        reply: oneshot::Sender<()>,
    },
    /// A connection closed. The host lets go of it, then acks.
    Close {
        conn_id: ConnId,
        ack: oneshot::Sender<()>,
    },
    /// A heartbeat is due.
    Heartbeat,
    /// Sent by a claim's reconnect timer: release each claim whose connection stayed gone past
    /// the reconnect window.
    ReleaseLapsedClaims,
    Stop,
}

/// A client message the game port could not read, sent from the game port to the host:
/// the `id` it named, if any, and why.
pub(super) struct MessageRefusal {
    pub(super) id: Option<String>,
    pub(super) code: Reason,
}

/// Tells the host a connection closed, and waits until the host has let go of it.
pub(super) async fn report_close(tx: &Sender<Request>, conn_id: ConnId) {
    let (ack_tx, ack_rx) = oneshot::channel();
    if tx
        .send(Request::Close {
            conn_id,
            ack: ack_tx,
        })
        .is_err()
    {
        return;
    }
    let _ = ack_rx.await;
}

pub(crate) struct Host {
    session: spookery_engine::Session,
    claims: Claims,
    /// The `seq` of the last message sent.
    seq: u64,
    /// The pack's verbs, which are player commands too.
    verb_ids: Vec<String>,
    /// What each login says of the pack's assets.
    asset_bundle: AssetBundle,
    heartbeat: Heartbeat,
    /// A claim's reconnect timer sends `Request::ReleaseLapsedClaims` through it.
    reconnect_timer_tx: Sender<Request>,
    out: Box<dyn Write>,
}

impl Host {
    pub(crate) fn new(
        session: spookery_engine::Session,
        asset_bundle: AssetBundle,
        heartbeat: Heartbeat,
        reconnect_timer_tx: Sender<Request>,
        out: Box<dyn Write>,
    ) -> Self {
        let verb_ids = session.list_verb_ids();
        Self {
            session,
            claims: Claims::default(),
            seq: 0,
            verb_ids,
            asset_bundle,
            heartbeat,
            reconnect_timer_tx,
            out,
        }
    }

    /// Report the divergence the session opened with, then answer requests until `Stop`, then
    /// close the session. A store error ends the host.
    pub(crate) fn run(mut self, rx: Receiver<Request>) -> Result<(), Error> {
        if let Some(divergence) = self.session.divergence() {
            verification::report_divergence(&mut *self.out, divergence);
        }
        loop {
            self.heartbeat.set_pace(self.choose_pace());
            let request = rx.recv().map_err(|_| Error::Reason(Reason::NotInSpec))?;
            let mut handled = Ok(());
            match request {
                Request::Open {
                    conn_id,
                    role,
                    messages_tx,
                    reply,
                } => {
                    let opened = self.open(conn_id, role, messages_tx);
                    let took = opened.is_ok();
                    if reply.send(opened).is_err() && took {
                        if self.claims.gm_conn_id() == Some(conn_id) {
                            self.release_gm();
                        }
                        self.drop_connection(conn_id);
                    }
                }
                Request::Message {
                    conn_id,
                    message: received,
                    reply,
                } => {
                    self.handle_message(conn_id, received);
                    let _ = reply.send(());
                }
                Request::Close { conn_id, ack } => {
                    self.drop_connection(conn_id);
                    let _ = ack.send(());
                }
                Request::Heartbeat => handled = self.run_due_rounds(),
                Request::ReleaseLapsedClaims => self.release_lapsed_claims(),
                Request::Stop => {
                    self.claims = Claims::default();
                    return self.close();
                }
            }
            handled.map_err(Error::Reason)?;
        }
    }

    /// Close the session: commit its pending line and verify the lines past the last verified
    /// one. Other requests are dropped.
    fn close(mut self) -> Result<(), Error> {
        if let Some(divergence) = startup::close(&mut self.session).map_err(Error::Reason)? {
            verification::report_divergence(&mut *self.out, &divergence);
        }
        Ok(())
    }

    /// Opens the connection and sends its login. A GM connection takes the free GM claim, and
    /// its login carries the claim's token. While the GM claim's connection is gone, a GM
    /// connection opens with no claim. A GM connection while another drives the GM claim is
    /// refused, and the connection sends that refusal itself.
    pub(crate) fn open(
        &mut self,
        conn_id: ConnId,
        role: Role,
        messages_tx: MessageSender,
    ) -> Result<(), Box<HostMessage>> {
        if role == Role::Gm && self.claims.gm_conn_id().is_some() {
            tracing::debug!(conn_id = %conn_id, code = Reason::GmTaken.as_str(), "GM claim refused");
            let seq = self.next_seq();
            let refused =
                dispatch::stamp_message(seq, None, HostPayload::Refused(Reason::GmTaken.into()));
            return Err(Box::new(refused));
        }
        let gm_claim =
            (role == Role::Gm && self.claims.gm_claim.is_none()).then(|| Claim::new_gm(conn_id));
        tracing::debug!(conn_id = %conn_id, ?role, "connection opened");
        self.claims.connections.push(Connection {
            id: conn_id,
            role,
            messages_tx,
        });
        let mut commands: Vec<String> = COMMANDS
            .iter()
            .filter(|command| command.role == role)
            .map(|command| command.id.to_string())
            .collect();
        let (mut open, mut taken, mut pc_names) = (Vec::new(), Vec::new(), BTreeMap::new());
        if role == Role::Pc {
            commands.extend(self.verb_ids.iter().cloned());
            (open, taken) = self.list_open_and_taken();
            let defs = self.session.defs();
            let ids = open.iter().chain(&taken);
            let name = |id: &String| defs.cast[id.as_str()].name.clone();
            pc_names = ids.map(|id| (id.clone(), name(id))).collect();
        }
        let login = HostMessage {
            id: None,
            seq: None,
            reply_to: None,
            payload: HostPayload::Login {
                version: VERSION,
                commands,
                token: gm_claim
                    .as_ref()
                    .map(|claim| claim.token().to_string())
                    .unwrap_or_default(),
                open,
                taken,
                pc_names,
                pack: (role == Role::Gm).then(|| self.session.build_pack_summary()),
                asset_bundle: self.asset_bundle.clone(),
            },
        };
        self.send(conn_id, &login);
        if gm_claim.is_some() && self.claims.get_connection(conn_id).is_some() {
            tracing::info!(conn_id = %conn_id, "GM claim opened");
            self.claims.gm_claim = gm_claim;
        }
        Ok(())
    }

    /// The login's `open` and `taken`: the PCs nobody holds now, and the PCs held now.
    fn list_open_and_taken(&self) -> (Vec<String>, Vec<String>) {
        let presence = self.claims.build_presence();
        self.session
            .list_pcs()
            .map(ActorId::to_string)
            .partition(|id| {
                !presence
                    .actors_present
                    .iter()
                    .any(|actor_id| actor_id == id.as_str())
            })
    }

    pub(crate) fn handle_message(
        &mut self,
        conn_id: ConnId,
        received: Result<ClientMessage, MessageRefusal>,
    ) {
        let Some(role) = self
            .claims
            .get_connection(conn_id)
            .map(|connection| connection.role)
        else {
            return;
        };
        let ClientMessage { id, payload, .. } = match received {
            Ok(message) => message,
            Err(MessageRefusal { id, code }) => {
                return self.reply(conn_id, id, HostPayload::Refused(code.into()))
            }
        };
        tracing::debug!(conn_id = %conn_id, ?role, command_id = %payload.kind, "command received");
        match role {
            Role::Pc => self.handle_pc_command(conn_id, id, payload),
            Role::Gm => self.handle_gm_command(conn_id, id, payload),
        }
    }

    fn handle_gm_command(&mut self, conn_id: ConnId, id: Option<String>, payload: ClientPayload) {
        if payload.kind == "claim" {
            return self.claim_gm_by_token(conn_id, id, &payload.args);
        }
        if self.claims.gm_conn_id() != Some(conn_id) {
            return self.reply(conn_id, id, HostPayload::Refused(Reason::NotInSpec.into()));
        }
        let presence = self.claims.build_presence();
        let reply = gm::run(&mut self.session, &presence, &payload.kind, &payload.args)
            .unwrap_or_else(Reply::new_refusal);
        match &reply.speech {
            Some(speech) => self.notify_recipients(speech, Some((conn_id, id))),
            None => self.reply(conn_id, id, reply.payload),
        }
        if reply.release_claim {
            self.release_gm();
        }
    }

    /// Releases the GM claim and says so on the host console, so the operator sees the GM
    /// role is free.
    fn release_gm(&mut self) {
        self.claims.gm_claim = None;
        let _ = writeln!(self.out, "gm claim released");
        let _ = self.out.flush();
    }

    /// The pace the claims and the queue call for. A claim whose connection dropped holds until the
    /// host releases it.
    fn choose_pace(&self) -> Pace {
        let is_gm_claimed = self.claims.gm_claim.is_some();
        let has_queue = !self.session.queued_intents().is_empty();
        if !self.claims.pc_claims.is_empty() || (is_gm_claimed && has_queue) {
            Pace::Live
        } else if !is_gm_claimed && self.session.defs().world.time.idle_rounds {
            Pace::Idle
        } else {
            Pace::Stopped
        }
    }

    /// Runs the rounds a heartbeat calls for, then schedules the next heartbeat: one round while
    /// someone plays, or the idle rounds due while nobody holds a claim.
    fn run_due_rounds(&mut self) -> Result<(), Reason> {
        match self.choose_pace() {
            Pace::Live => self.run_live_round(),
            Pace::Idle => self.commit_idle_rounds()?,
            Pace::Stopped => {}
        }
        self.heartbeat.schedule_next();
        Ok(())
    }

    fn commit_idle_rounds(&mut self) -> Result<(), Reason> {
        let outputs = (self.session).commit_due_idle_rounds(read_clock_unix_secs())?;
        if outputs.iter().any(Output::has_checkpoint) {
            self.verify();
        }
        Ok(())
    }

    /// Runs the queue as one round. A round that fails refuses each verb it held, and the next
    /// heartbeat tries again without them.
    fn run_live_round(&mut self) {
        match self.run_round() {
            Ok(Some(output)) => self.notify_after_round(&output),
            Ok(None) => {}
            Err(code) => self.refuse_queue(code),
        }
    }

    /// Run one round for the players present. `None` when it changed nothing.
    pub(crate) fn run_round(&mut self) -> Result<Option<Output>, Reason> {
        let presence = self.claims.build_presence();
        (self.session).run_heartbeat(&presence, read_clock_unix_secs())
    }

    /// Empties the queue of a round that failed, telling each player whose verb it held and the GM.
    fn refuse_queue(&mut self, code: Reason) {
        tracing::warn!(code = code.as_str(), "round not committed");
        let queue = self.session.take_queue();
        if queue.is_empty() {
            return;
        }
        for intent in queue
            .iter()
            .filter(|intent| intent.source == Source::Player)
        {
            if let Some(actor_id) = &intent.actor_id {
                self.notify_pc(actor_id, HostPayload::Refused(code.into()));
            }
        }
        let seq = self.next_seq();
        let refused = HostPayload::Refused(code.into());
        self.send_to_gm(dispatch::stamp_message(seq, None, refused));
    }

    /// The one order after a round: a `round` to every claim, the GM's with the report of what it
    /// did, then each player's attempt outcomes, view and texts, then the digest, and a
    /// verification runs when the round committed a checkpoint.
    pub(crate) fn notify_after_round(&mut self, output: &Output) {
        let presence = self.claims.build_presence();
        let players = &presence.actors_present;
        if let Some(commit) = &output.commit {
            let seq = self.next_seq();
            let build_round = |report| {
                let payload = HostPayload::Round {
                    round_index: commit.round_index,
                    world_time: commit.world_time,
                    report,
                };
                dispatch::stamp_message(seq, None, payload)
            };
            for actor_id in players {
                self.send_to_pc(actor_id, build_round(None));
            }
            let report = message_payload::build_round_report(output, players);
            self.send_to_gm(build_round(Some(report)));
        }
        for actor_id in players {
            let mut payloads = message_payload::build_for_attempts(&output.reports, actor_id);
            match perceive_view(&self.session, &presence, actor_id) {
                Ok(view) => payloads.push(view),
                Err(code) => payloads.push(HostPayload::Refused(code.into())),
            }
            for text in message_payload::list_viewer_texts(&output.texts, actor_id) {
                payloads.push(HostPayload::Text { text });
            }
            for viewer_changes in &output.seen {
                if viewer_changes.viewer_id == *actor_id && !viewer_changes.changes.is_empty() {
                    payloads.push(HostPayload::Changes {
                        viewer_id: actor_id.to_string(),
                        changes: viewer_changes.changes.clone(),
                    });
                }
            }
            for payload in payloads {
                self.notify_pc(actor_id, payload);
            }
        }
        self.write_digest(Some(output));
        if output.has_checkpoint() {
            self.verify();
        }
    }

    /// Drops a connection. Dropping it cancels its socket. A claim it drove, the GM's or a PC's,
    /// is held for its token through the reconnect window, then released.
    fn drop_connection(&mut self, conn_id: ConnId) {
        tracing::debug!(conn_id = %conn_id, "connection closed");
        let claim = if self.claims.gm_conn_id() == Some(conn_id) {
            self.claims.gm_claim.as_mut()
        } else {
            self.claims.get_pc_claim_mut(conn_id)
        };
        if let Some(claim) = claim {
            let dropped_at = tokio::time::Instant::now();
            claim.conn_id = None;
            claim.dropped_at = Some(dropped_at);
            let reconnect_timer_tx = self.reconnect_timer_tx.clone();
            tokio::spawn(async move {
                tokio::time::sleep_until(dropped_at + RECONNECT_WINDOW).await;
                let _ = reconnect_timer_tx.send(Request::ReleaseLapsedClaims);
            });
        }
        self.claims.take_connection(conn_id);
    }

    fn write_digest(&mut self, output: Option<&Output>) {
        let text = self.session.render_digest(output);
        if !text.is_empty() {
            let _ = self.out.write_all(text.as_bytes());
            let _ = self.out.flush();
        }
    }
}

/// A command's arguments, or `None` when they do not fit its type.
fn try_parse_args<T: serde::de::DeserializeOwned>(args: &Map<String, Value>) -> Option<T> {
    parse_args(args).ok()
}

fn perceive_view(
    session: &spookery_engine::Session,
    presence: &Presence,
    actor_id: &ActorId,
) -> Result<HostPayload, Reason> {
    let view = session.perceive(presence, actor_id.as_str())?;
    Ok(message_payload::build_view(&view))
}
