//! The host, the one owner of the session and its claims: connections, commands, say and rounds.
//! Every message it sends but a hello takes the next `seq` from its one counter.

mod verification;

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::mpsc::{Receiver, Sender};

use serde_json::{Map, Value};
use spookery_engine::verification::rounds;
use spookery_engine::{startup, tape, ActorId, Presence, Reason, RecipientLine};
use tokio::sync::{oneshot, watch};

use super::claims::{Claim, Claims};
use super::connection::{ConnId, Connection, MessageSender};
use super::gm::{self, Reply};
use super::message_body;
use super::wake_timer;
use super::Error;
use crate::protocol::{
    is_built_in, parse_args, Audience, ClaimArgs, ClientBody, ClientMessage, NoArgs, Role, SayArgs,
    ServerBody, ServerMessage, VerbArgs, COMMANDS, VERSION,
};

/// The host's cap. A pack may define more PCs than this.
const MAX_PLAYER_CLAIMS: usize = 3;

/// Commit a queued round, then fast-forward while every claimed PC is busy.
/// An empty queue only fast-forwards.
pub(crate) fn commit_then_fast_forward(
    session: &mut spookery_engine::Session,
    presence: &Presence,
) -> Result<Vec<spookery_engine::round::Output>, Reason> {
    let wall = wake_timer::format_now();
    session.commit_then_fast_forward(presence, &wall)
}

/// Sent from the game port, the MCP endpoint and the wake timer to the host thread.
pub(super) enum Request {
    /// A new connection for `role`. A GM connection claims the one GM role.
    Open {
        conn_id: ConnId,
        role: Role,
        messages_tx: MessageSender,
        reply: oneshot::Sender<Result<(), Box<ServerMessage>>>,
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
    /// One MCP tool call, as a client message. The reply is every message the host sent
    /// this connection while it ran the command, the command's own reply last.
    ToolCall {
        conn_id: ConnId,
        message: ClientMessage,
        reply: oneshot::Sender<Vec<ServerMessage>>,
    },
    Wake,
    /// A verification the host started has run on its own thread: its verdict, or `None` when
    /// the thread panicked.
    RecordVerification(Option<rounds::Verdict>),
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
    /// Each send restarts the wake timer.
    wake_timer_restart_tx: watch::Sender<u64>,
    /// While an MCP tool call runs: its connection, and the messages sent to it so far.
    tool_call: Option<(ConnId, Vec<ServerMessage>)>,
    /// Where a verification thread sends its result.
    requests: Sender<Request>,
    /// The verification thread, from its start until its verdict is recorded. The host starts
    /// at most one.
    verification_thread: Option<std::thread::JoinHandle<()>>,
    out: Box<dyn Write>,
}

impl Host {
    pub(crate) fn new(
        session: spookery_engine::Session,
        wake_timer_restart_tx: watch::Sender<u64>,
        requests: Sender<Request>,
        out: Box<dyn Write>,
    ) -> Self {
        let verb_ids = session.list_verb_ids();
        Self {
            session,
            claims: Claims::default(),
            seq: 0,
            verb_ids,
            wake_timer_restart_tx,
            tool_call: None,
            requests,
            verification_thread: None,
            out,
        }
    }

    /// Answer requests until `Stop`, then close the session. A store error ends the host.
    pub(crate) fn run(mut self, rx: Receiver<Request>) -> Result<(), Error> {
        loop {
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
                Request::ToolCall {
                    conn_id,
                    message,
                    reply,
                } => {
                    self.tool_call = Some((conn_id, Vec::new()));
                    if self.claims.get_connection(conn_id).is_some() {
                        self.handle_message(conn_id, Ok(message));
                    } else {
                        let refused = ServerBody::Refused(Reason::NotInSpec.into());
                        self.reply(conn_id, message.id, refused);
                    }
                    let messages = self.tool_call.take().map(|(_, messages)| messages);
                    let _ = reply.send(messages.unwrap_or_default());
                }
                Request::Wake => handled = self.wake(),
                Request::RecordVerification(verdict) => {
                    if self.record_verification(verdict) {
                        self.start_verification();
                    }
                }
                Request::Stop => {
                    self.claims = Claims::default();
                    return self.close(&rx);
                }
            }
            handled.map_err(Error::Reason)?;
        }
    }

    /// Wait for the verification that runs, if one does, then close the session: commit its
    /// pending line and verify the lines past the last verified one. Other requests are dropped.
    fn close(mut self, rx: &Receiver<Request>) -> Result<(), Error> {
        self.wait_for_verification(rx);
        if let Some(divergence) = startup::close(&mut self.session).map_err(Error::Reason)? {
            self.report_divergence(&divergence);
        }
        Ok(())
    }

    /// Opens the connection and sends its hello. A GM connection while the GM role is claimed, or a
    /// second one for an MCP session that already has its stream, is refused, and the
    /// connection sends that refusal itself.
    fn open(
        &mut self,
        conn_id: ConnId,
        role: Role,
        out: MessageSender,
    ) -> Result<(), Box<ServerMessage>> {
        if role == Role::Gm
            && (self.claims.gm_conn_id.is_some() || self.claims.get_connection(conn_id).is_some())
        {
            tracing::debug!(conn_id = %conn_id, code = Reason::SessionFull.as_str(), "GM claim refused");
            let seq = self.next_seq();
            let refused = stamp_message(seq, None, ServerBody::Refused(Reason::SessionFull.into()));
            return Err(Box::new(refused));
        }
        if role == Role::Gm {
            tracing::info!(conn_id = %conn_id, "GM claim opened");
            self.claims.gm_conn_id = Some(conn_id);
        }
        tracing::debug!(conn_id = %conn_id, ?role, "connection opened");
        self.claims.connections.push(Connection {
            id: conn_id,
            role,
            out,
        });
        let mut commands: Vec<String> = COMMANDS
            .iter()
            .filter(|command| command.role == role)
            .map(|command| command.id.to_string())
            .collect();
        let (mut open, mut taken, mut pc_names) = (Vec::new(), Vec::new(), BTreeMap::new());
        if role == Role::Pc {
            commands.extend(self.verb_ids.iter().cloned());
            (open, taken) = self.open_and_taken();
            let defs = self.session.defs();
            let ids = open.iter().chain(&taken);
            let name = |id: &String| defs.cast[id.as_str()].name.clone();
            pc_names = ids.map(|id| (id.clone(), name(id))).collect();
        }
        let hello = ServerMessage {
            id: None,
            seq: None,
            reply_to: None,
            body: ServerBody::Hello {
                version: VERSION,
                commands,
                open,
                taken,
                pc_names,
            },
        };
        self.send(conn_id, hello);
        Ok(())
    }

    /// The hello's `open` and `taken`: the PCs nobody holds now, and the PCs held now.
    fn open_and_taken(&self) -> (Vec<String>, Vec<String>) {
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

    fn handle_message(&mut self, conn_id: ConnId, received: Result<ClientMessage, MessageRefusal>) {
        let Some(role) = self
            .claims
            .get_connection(conn_id)
            .map(|connection| connection.role)
        else {
            return;
        };
        let ClientMessage { id, body, .. } = match received {
            Ok(message) => message,
            Err(MessageRefusal { id, code }) => {
                return self.reply(conn_id, id, ServerBody::Refused(code.into()))
            }
        };
        tracing::debug!(conn_id = %conn_id, ?role, command_id = %body.kind, "command received");
        match role {
            Role::Pc => self.handle_player_command(conn_id, id, body),
            Role::Gm => self.handle_gm_command(conn_id, id, body),
        }
    }

    fn handle_player_command(&mut self, conn_id: ConnId, id: Option<String>, body: ClientBody) {
        let ClientBody {
            kind: command,
            args,
        } = body;
        let built_in = is_built_in(Role::Pc, &command);
        if !built_in && !self.verb_ids.contains(&command) {
            return self.reply(conn_id, id, ServerBody::Refused(Reason::Schema.into()));
        }
        if command == "claim" {
            return self.claim(conn_id, id, &args);
        }
        let Some(actor_id) = self
            .claims
            .get_claim(conn_id)
            .map(|claim| claim.actor_id.clone())
        else {
            return self.reply(conn_id, id, ServerBody::Refused(Reason::ChoosePc.into()));
        };
        let presence = self.claims.build_presence();
        let body = match command.as_str() {
            "release" if try_parse_args::<NoArgs>(&args).is_some() => {
                return self.release_claim(conn_id, id)
            }
            "say" => match try_parse_args::<SayArgs>(&args)
                .filter(|say_args| say_args.npc_id.is_none())
            {
                Some(SayArgs {
                    to: Some(to), text, ..
                }) => return self.say_as_player(conn_id, id, &actor_id, &to, &text),
                _ => ServerBody::Refused(Reason::Schema.into()),
            },
            "look" if try_parse_args::<NoArgs>(&args).is_some() => {
                match self.session.perceive(&presence, actor_id.as_str()) {
                    Ok(view) => message_body::build_view(&view),
                    Err(code) => ServerBody::Refused(code.into()),
                }
            }
            "help" if try_parse_args::<NoArgs>(&args).is_some() => {
                match self.session.build_help(&presence, &actor_id) {
                    Ok(commands) => ServerBody::Help { commands },
                    Err(code) => ServerBody::Refused(code.into()),
                }
            }
            "map" if try_parse_args::<NoArgs>(&args).is_some() => {
                match self.session.build_map(&actor_id) {
                    Ok(places) => ServerBody::Map { places },
                    Err(code) => ServerBody::Refused(code.into()),
                }
            }
            "release" | "look" | "help" | "map" => ServerBody::Refused(Reason::Schema.into()),
            _ => match try_parse_args::<VerbArgs>(&args) {
                Some(verb_args) => {
                    return self.play_verb(conn_id, id, &actor_id, &command, verb_args.target)
                }
                None => ServerBody::Refused(Reason::Schema.into()),
            },
        };
        self.reply(conn_id, id, body);
    }

    /// A claim takes a free PC, or by its token takes back one this player held. The reply
    /// is `claimed`, then a resume and a view.
    fn claim(&mut self, conn_id: ConnId, id: Option<String>, args: &Map<String, Value>) {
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
        if presence.actors_present.len() >= MAX_PLAYER_CLAIMS {
            return Err(Reason::SessionFull);
        }
        let actor_id = self.session.resolve_pc(text)?.ok_or(Reason::Schema)?;
        if presence.actors_present.contains(&actor_id) {
            return Err(Reason::PcTaken);
        }
        let scrollback = self.session.read_player_scrollback(&actor_id)?;
        let claim = Claim::new(uuid::Uuid::new_v4().simple().to_string(), actor_id.clone());
        let claim_reply =
            message_body::build_claim_reply(self.session.world(), &claim, &scrollback, 0);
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
        let claim_reply =
            message_body::build_claim_reply(self.session.world(), claim, &[], last_seq);
        Ok((token.to_string(), claim.actor_id.clone(), claim_reply))
    }

    fn release_claim(&mut self, conn_id: ConnId, id: Option<String>) {
        if let Some(claim) = self.claims.get_claim(conn_id) {
            tracing::info!(conn_id = %conn_id, actor_id = %claim.actor_id, "PC released");
        }
        self.claims
            .pc_claims
            .retain(|claim| claim.conn_id != Some(conn_id));
        self.reply(conn_id, id, ServerBody::Released);
        self.announce_presence();
    }

    fn say_as_player(
        &mut self,
        conn_id: ConnId,
        id: Option<String>,
        actor_id: &ActorId,
        to: &Audience,
        text: &str,
    ) {
        let presence = self.claims.build_presence();
        match self.session.say_as_player(&presence, actor_id, to, text) {
            Ok(speech) => self.notify_recipients(&speech, Some((conn_id, id))),
            Err(refusal) => self.reply(conn_id, id, ServerBody::Refused(refusal)),
        }
    }

    /// With the GM role claimed, a verb waits for `commit`, and the GM hears it queued. Without
    /// one it commits its own round, and a busy PC's verb plays the rounds its action still
    /// needs. Either way the reply follows what the verb wrote.
    fn play_verb(
        &mut self,
        conn_id: ConnId,
        id: Option<String>,
        actor_id: &ActorId,
        verb_id: &str,
        target: Option<String>,
    ) {
        let gm_conn_id = self.claims.gm_conn_id;
        let presence = self.claims.build_presence();
        let target = target.filter(|target| !target.is_empty());
        let reply =
            match self
                .session
                .queue_player_verb(&presence, actor_id, verb_id, target.as_deref())
            {
                Ok((queued, target)) => ServerBody::Queued {
                    intent: queued.id,
                    actor_id: queued.actor_id,
                    verb_id: queued.verb_id,
                    target,
                },
                Err(refused) if gm_conn_id.is_none() && refused.code == Reason::Busy => {
                    ServerBody::Refused(message_body::build_refusal(&refused))
                }
                Err(refused) => {
                    return self.reply(
                        conn_id,
                        id,
                        ServerBody::Refused(message_body::build_refusal(&refused)),
                    );
                }
            };
        if let Some(gm_conn_id) = gm_conn_id {
            let seq = self.next_seq();
            self.send_to_pc(actor_id, stamp_message(seq, id, reply.clone()));
            return self.send(gm_conn_id, stamp_message(seq, None, reply));
        }
        match commit_then_fast_forward(&mut self.session, &presence) {
            Ok(outputs) => {
                self.reply(conn_id, id, reply);
                self.notify_after_rounds(&outputs);
            }
            Err(code) => self.reply(conn_id, id, ServerBody::Refused(code.into())),
        }
    }

    fn handle_gm_command(&mut self, conn_id: ConnId, id: Option<String>, body: ClientBody) {
        if self.claims.gm_conn_id != Some(conn_id) {
            return self.reply(conn_id, id, ServerBody::Refused(Reason::NotInSpec.into()));
        }
        let presence = self.claims.build_presence();
        let reply = gm::run(&mut self.session, &presence, &body.kind, &body.args)
            .unwrap_or_else(Reply::refused);
        self.notify_after_rounds(&reply.outputs);
        match &reply.speech {
            Some(speech) => self.notify_recipients(speech, Some((conn_id, id))),
            None => self.reply(conn_id, id, reply.body),
        }
        if reply.release_claim {
            self.release_gm();
        }
    }

    /// Releases the GM claim and says so on the host console, so the operator sees the GM
    /// role is free.
    fn release_gm(&mut self) {
        self.claims.gm_conn_id = None;
        let _ = writeln!(self.out, "gm claim released");
        let _ = self.out.flush();
    }

    /// Plays the idle rounds due while nobody holds a claim, and starts a verification when one of
    /// them committed a checkpoint. A claim whose connection dropped still holds its PC.
    fn wake(&mut self) -> Result<(), Reason> {
        if !self.claims.pc_claims.is_empty() || self.claims.gm_conn_id.is_some() {
            return Ok(());
        }
        let world_time_before = self.session.world().world_time;
        let checkpoint_committed = wake_timer::play_if_due(&mut self.session)?;
        if self.session.world().world_time != world_time_before {
            self.restart_wake_timer();
        }
        if checkpoint_committed {
            self.start_verification();
        }
        Ok(())
    }

    /// The one order after rounds: a `round` to every claim, then each player's attempt
    /// outcomes, resume, view and lines, then the digest, then the wake timer restarts.
    fn notify_after_rounds(&mut self, outputs: &[spookery_engine::round::Output]) {
        if outputs.is_empty() {
            return;
        }
        let players: Vec<ActorId> = self
            .claims
            .pc_claims
            .iter()
            .map(|claim| claim.actor_id.clone())
            .collect();
        for commit in outputs.iter().filter_map(|output| output.commit.as_ref()) {
            let seq = self.next_seq();
            let body = ServerBody::Round {
                round_index: commit.round_index,
                world_time: commit.world_time,
            };
            let round = stamp_message(seq, None, body);
            for actor_id in &players {
                self.send_to_pc(actor_id, round.clone());
            }
            if let Some(gm_conn_id) = self.claims.gm_conn_id {
                self.send(gm_conn_id, round);
            }
        }
        let presence = self.claims.build_presence();
        for actor_id in players {
            let mut bodies: Vec<ServerBody> = outputs
                .iter()
                .flat_map(|output| message_body::build_for_attempts(&output.reports, &actor_id))
                .collect();
            match build_resume_and_view(&self.session, &presence, &actor_id) {
                Ok([resume, view]) => bodies.extend([resume, view]),
                Err(code) => bodies.push(ServerBody::Refused(code.into())),
            }
            for output in outputs {
                for text in list_narrate_lines(&output.lines, &actor_id) {
                    bodies.push(ServerBody::Lines { text });
                }
                for viewer_changes in &output.seen {
                    if viewer_changes.viewer_id == actor_id && !viewer_changes.changes.is_empty() {
                        bodies.push(ServerBody::Changes {
                            viewer_id: actor_id.to_string(),
                            changes: viewer_changes.changes.clone(),
                        });
                    }
                }
            }
            for body in bodies {
                self.notify_pc(&actor_id, body);
            }
        }
        self.write_digest(outputs);
        self.restart_wake_timer();
        if outputs
            .iter()
            .any(spookery_engine::round::Output::has_checkpoint)
        {
            self.start_verification();
        }
    }

    fn restart_wake_timer(&self) {
        self.wake_timer_restart_tx
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// The one speech path: the host's tape line, then one `say` with one `seq` to the GM and
    /// to each player who hears it. The sender's copy is its reply.
    fn notify_recipients(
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
            let body = ServerBody::Say(message_body::build_speech(speech, true));
            self.send(gm_conn_id, stamp_message(seq, reply_to(gm_conn_id), body));
        }
        for (actor_id, conn_id) in recipients {
            let body = ServerBody::Say(message_body::build_speech(speech, false));
            let message = stamp_message(seq, conn_id.and_then(reply_to), body);
            self.send_to_pc(&actor_id, message);
        }
    }

    /// Tells the GM who is present now, and the host.
    fn announce_presence(&mut self) {
        if let Some(gm_conn_id) = self.claims.gm_conn_id {
            let seq = self.next_seq();
            let body = ServerBody::Presence {
                actors_present: self
                    .claims
                    .build_presence()
                    .actors_present
                    .into_iter()
                    .map(String::from)
                    .collect(),
            };
            self.send(gm_conn_id, stamp_message(seq, None, body));
        }
        self.write_digest(&[]);
    }

    /// The next `seq`.
    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// The reply to the message `id` named. One to a connection that drives a claim goes
    /// to that PC.
    fn reply(&mut self, conn_id: ConnId, id: Option<String>, body: ServerBody) {
        if let ServerBody::Refused(refused) = &body {
            tracing::debug!(conn_id = %conn_id, code = refused.code.as_str(), "refused");
        }
        let seq = self.next_seq();
        let message = stamp_message(seq, id, body);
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
    fn notify(&mut self, conn_id: ConnId, body: ServerBody) {
        self.reply(conn_id, None, body);
    }

    /// A message that answers nothing, to a PC.
    fn notify_pc(&mut self, actor_id: &ActorId, body: ServerBody) {
        let seq = self.next_seq();
        self.send_to_pc(actor_id, stamp_message(seq, None, body));
    }

    /// Keeps the message on the PC's claim for a reconnect, and sends it if a connection
    /// drives that claim.
    fn send_to_pc(&mut self, actor_id: &ActorId, message: ServerMessage) {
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
    fn send(&mut self, conn_id: ConnId, message: ServerMessage) {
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

    /// Drops a connection. Dropping it cancels its socket. A claim it drove is held
    /// for its token, and a GM claim it held is released.
    fn drop_connection(&mut self, conn_id: ConnId) {
        tracing::debug!(conn_id = %conn_id, "connection closed");
        if self.claims.gm_conn_id == Some(conn_id) {
            self.release_gm();
        }
        if let Some(claim) = self.claims.get_claim_mut(conn_id) {
            claim.conn_id = None;
        }
        self.claims.take_connection(conn_id);
    }

    fn write_digest(&mut self, outputs: &[spookery_engine::round::Output]) {
        let text = self.session.render_digest(outputs);
        if !text.is_empty() {
            let _ = self.out.write_all(text.as_bytes());
            let _ = self.out.flush();
        }
    }
}

fn stamp_message(seq: u64, reply_to: Option<String>, body: ServerBody) -> ServerMessage {
    ServerMessage {
        id: None,
        seq: Some(seq),
        reply_to,
        body,
    }
}

/// A command's arguments, or `None` when they do not fit its type.
fn try_parse_args<T: serde::de::DeserializeOwned>(args: &Map<String, Value>) -> Option<T> {
    parse_args(Some(args)).ok()
}

fn list_narrate_lines(lines: &[RecipientLine], viewer_id: &ActorId) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        if line.actor_id == *viewer_id && !out.contains(&line.text) {
            out.push(line.text.clone());
        }
    }
    out
}

fn build_resume_and_view(
    session: &spookery_engine::Session,
    presence: &Presence,
    actor_id: &ActorId,
) -> Result<[ServerBody; 2], Reason> {
    let view = session.perceive(presence, actor_id.as_str())?;
    Ok([
        message_body::build_resume(&view),
        message_body::build_view(&view),
    ])
}
