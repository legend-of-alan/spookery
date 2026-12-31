//! The host, the one owner of the session and its claims: connections, commands and say.
//! Every message it sends but a login takes the next `seq` from its one counter.

mod claims;
mod dispatch;
mod player;
mod rounds;
mod verification;

use std::collections::BTreeMap;
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use spookery_engine::{startup, ActorId, Presence, Reason};
use tokio::runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio::time;

use super::connection::{ConnId, Connection, MessageSender};
use super::gm::{self, Reply};
use super::heartbeat::Heartbeat;
use super::message_payload;
use super::Error;
use crate::protocol::{
    parse_args, AssetBundle, ClientMessage, ClientPayload, HostMessage, HostPayload, Role,
    COMMANDS, VERSION,
};
use claims::{Claim, Claims};

/// The host clock's seconds since the Unix epoch, the one read of the host's clock. A clock set
/// before the epoch reads as 0.
pub fn read_clock_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Sent from the game port, and from `serve` when it shuts down, to the host thread.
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
    Stop,
}

/// A client message the game port could not read, sent from the game port to the host:
/// the `id` it named, if any, and why.
pub(super) struct MessageRefusal {
    pub(super) id: Option<String>,
    pub(super) code: Reason,
}

/// Tells the host a connection closed, and waits until the host has let go of it.
pub(super) async fn report_close(requests_tx: &UnboundedSender<Request>, conn_id: ConnId) {
    let (ack_tx, ack_rx) = oneshot::channel();
    if requests_tx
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
    /// The round index at which the GM was last told of each NPC's choice.
    last_reported_npc_decision_rounds: BTreeMap<String, u64>,
    /// Whether the host console already shows that rounds fail. The next round that does not fail
    /// clears it.
    is_failure_reported: bool,
    out: Box<dyn Write>,
}

impl Host {
    pub(crate) fn new(
        session: spookery_engine::Session,
        asset_bundle: AssetBundle,
        heartbeat: Heartbeat,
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
            last_reported_npc_decision_rounds: BTreeMap::new(),
            is_failure_reported: false,
            out,
        }
    }

    /// Report the divergence the session opened with, then answer requests and run what is due
    /// until `Stop`, then close the session. A store error ends the host. Call it on a blocking
    /// thread of a tokio runtime. Its deadlines follow that runtime's clock.
    pub(crate) fn run(mut self, mut requests_rx: UnboundedReceiver<Request>) -> Result<(), Error> {
        let runtime = runtime::Handle::current();
        if let Some(divergence) = self.session.divergence() {
            verification::report_divergence(&mut *self.out, divergence);
        }
        loop {
            self.heartbeat.set_pace(self.choose_pace());
            let received_request = runtime.block_on(async {
                match self.find_next_deadline() {
                    Some(deadline) => time::timeout_at(deadline, requests_rx.recv()).await,
                    None => Ok(requests_rx.recv().await),
                }
            });
            self.run_due_deadlines().map_err(Error::Reason)?;
            let Ok(request) = received_request else {
                continue;
            };
            match request.ok_or(Error::Reason(Reason::NotInSpec))? {
                Request::Open {
                    conn_id,
                    role,
                    messages_tx,
                    reply,
                } => {
                    let opened = self.open(conn_id, role, messages_tx);
                    let is_open = opened.is_ok();
                    if reply.send(opened).is_err() && is_open {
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
                Request::Stop => {
                    self.claims = Claims::default();
                    return self.close();
                }
            }
        }
    }

    /// When the host next has something to run without a request: a heartbeat, or the release of
    /// a claim whose connection is gone.
    fn find_next_deadline(&self) -> Option<time::Instant> {
        let next_reconnect_deadline = self.claims.find_next_reconnect_deadline();
        (self.heartbeat.next_at().into_iter())
            .chain(next_reconnect_deadline)
            .min()
    }

    /// Runs the rounds of a due heartbeat, then releases each claim past its reconnect deadline.
    /// Chooses the heartbeat's pace again after each.
    fn run_due_deadlines(&mut self) -> Result<(), Reason> {
        let next_heartbeat_at = self.heartbeat.next_at();
        if next_heartbeat_at.is_some_and(|due_at| due_at <= time::Instant::now()) {
            self.run_due_rounds()?;
            self.heartbeat.set_pace(self.choose_pace());
        }
        self.release_lapsed_claims();
        self.heartbeat.set_pace(self.choose_pace());
        Ok(())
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
            claim.conn_id = None;
            claim.dropped_at = Some(time::Instant::now());
        }
        self.claims.take_connection(conn_id);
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

/// A host on `pack` with no console.
#[cfg(test)]
fn build_for_test(pack: &std::path::Path) -> Host {
    let heartbeat = Heartbeat::new(std::time::Duration::ZERO, std::time::Duration::ZERO);
    let session = spookery_engine::testing::resume(pack);
    let asset_bundle = super::assets::build_bundle(&session).unwrap().summary;
    Host::new(session, asset_bundle, heartbeat, Box::new(std::io::sink()))
}
