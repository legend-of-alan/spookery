//! A host with no game port, for the host's bench: its connections queue their messages here.

use std::sync::atomic::AtomicU64;
use std::time::Duration;

use serde_json::{json, Value};
use spookery_engine::{round, Reason, Session};

use crate::assets;
use crate::connection::{self, ConnId, MessageReceiver};
use crate::heartbeat::Heartbeat;
use crate::host::Host;
use crate::protocol::{ClientMessage, Role};

/// A host whose GM claim and every PC of the pack are held, with no heartbeat of its own.
pub struct FullHost {
    host: Host,
    /// Each PC's connection, in the pack's order.
    player_conn_ids: Vec<ConnId>,
    message_queues: Vec<MessageReceiver>,
}

impl FullHost {
    /// Open the GM's connection and one for each PC, and claim them all.
    pub fn new(session: Session) -> Self {
        let actor_ids: Vec<_> = session.list_pcs().cloned().collect();
        let asset_bundle = assets::build_bundle(&session).expect("the pack's assets pass");
        let (heartbeat, _) = Heartbeat::new(Duration::ZERO, Duration::ZERO);
        let (reconnect_timer_tx, _) = std::sync::mpsc::channel();
        let mut full_host = Self {
            host: Host::new(
                session,
                asset_bundle.summary.clone(),
                heartbeat,
                reconnect_timer_tx,
                Box::new(std::io::sink()),
            ),
            player_conn_ids: Vec::new(),
            message_queues: Vec::new(),
        };
        let next_conn_id = AtomicU64::new(0);
        full_host.open(ConnId::new(&next_conn_id), Role::Gm);
        for actor_id in &actor_ids {
            let conn_id = ConnId::new(&next_conn_id);
            full_host.open(conn_id, Role::Pc);
            full_host.player_conn_ids.push(conn_id);
            full_host.run_command(conn_id, "claim", json!({ "actor": actor_id.as_str() }));
        }
        full_host
    }

    fn open(&mut self, conn_id: ConnId, role: Role) {
        let (messages_tx, messages_rx) = connection::open_queue();
        let opened = self.host.open(conn_id, role, messages_tx);
        assert!(opened.is_ok(), "the host refused a connection");
        self.message_queues.push(messages_rx);
    }

    fn run_command(&mut self, conn_id: ConnId, command: &str, args: Value) {
        let message = ClientMessage::new("bench", command, args);
        self.host.handle_message(conn_id, Ok(message));
    }

    /// Queue `verb_id` for every PC, each from its own player.
    pub fn queue_for_players(&mut self, verb_id: &str) {
        for conn_id in self.player_conn_ids.clone() {
            self.run_command(conn_id, verb_id, json!({}));
        }
    }

    /// Run the round a heartbeat runs. `None` when it changed nothing.
    pub fn run_round(&mut self) -> Result<Option<round::Output>, Reason> {
        self.host.run_round()
    }

    /// Queue what `output` tells every player and the GM.
    pub fn notify_after_round(&mut self, output: &round::Output) {
        self.host.notify_after_round(output);
    }

    /// Take the messages off every queue: the GM's first, then each PC's.
    pub fn take_messages(&mut self) -> Vec<Vec<String>> {
        (self.message_queues.iter_mut())
            .map(MessageReceiver::take_queued)
            .collect()
    }
}
