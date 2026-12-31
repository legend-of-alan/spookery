//! When the host runs rounds, and what it sends about each one.

use std::io::Write;

use spookery_engine::round::Output;
use spookery_engine::{Reason, Source};

use super::{dispatch, perceive_view, read_clock_unix_secs, Host};
use crate::heartbeat::Pace;
use crate::message_payload;
use crate::protocol::{HostPayload, NpcDecision};

/// The fewest rounds from an NPC's last act, and from the last report of its choice, to the next
/// report of its choice to the GM.
const NPC_DECISION_COOLDOWN_ROUNDS: u64 = 50;

impl Host {
    /// The pace the claims and the queue call for. A claim whose connection dropped holds until the
    /// host releases it.
    pub(super) fn choose_pace(&self) -> Pace {
        let has_queue = !self.session.queued_intents().is_empty();
        if !self.claims.pc_claims.is_empty() || has_queue {
            Pace::Live
        } else if self.claims.gm_claim.is_none() && self.session.defs().world.time.idle_rounds {
            Pace::Idle
        } else {
            Pace::Stopped
        }
    }

    /// Runs the rounds a heartbeat calls for, then schedules the next heartbeat: one round while a
    /// PC is claimed or a verb is queued, or the idle rounds due while nobody holds a claim.
    pub(super) fn run_due_rounds(&mut self) -> Result<(), Reason> {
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
        if !outputs.is_empty() {
            self.is_failure_reported = false;
        }
        if outputs.iter().any(Output::has_checkpoint) {
            self.verify();
        }
        Ok(())
    }

    /// Runs the queue as one round. A round that fails refuses each verb it held, and the next
    /// heartbeat tries again without them.
    fn run_live_round(&mut self) {
        match self.run_round() {
            Ok(output) => {
                self.is_failure_reported = false;
                self.notify_after_round(&output);
            }
            Err(code) => self.refuse_queue(code),
        }
    }

    /// Run one round for the players present.
    pub(crate) fn run_round(&mut self) -> Result<Output, Reason> {
        let presence = self.claims.build_presence();
        (self.session).run_round(&presence, read_clock_unix_secs())
    }

    /// Empties the queue of a round that failed, telling each player whose verb it held and the GM.
    /// The host console shows the failure once, until a round runs.
    fn refuse_queue(&mut self, code: Reason) {
        if !self.is_failure_reported {
            self.is_failure_reported = true;
            let _ = writeln!(self.out, "round not committed: {}", code.as_str());
            let _ = self.out.flush();
        }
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
    /// verification runs when the round committed a checkpoint. After an empty tick only the GM
    /// gets its `round`, when an NPC's choice is due.
    pub(crate) fn notify_after_round(&mut self, output: &Output) {
        let presence = self.claims.build_presence();
        let players = &presence.actors_present;
        let npc_decisions = self.take_due_npc_decisions(output);
        let is_empty_tick = output.commit.is_none();
        if is_empty_tick && npc_decisions.is_empty() {
            return;
        }
        let seq = self.next_seq();
        let world = self.session.world();
        let (round_index, world_time) = (world.round_index, world.world_time);
        let build_round = |report| {
            let payload = HostPayload::Round {
                round_index,
                world_time,
                report,
            };
            dispatch::stamp_message(seq, None, payload)
        };
        let report = message_payload::build_round_report(output, players, npc_decisions);
        if is_empty_tick {
            self.send_to_gm(build_round(Some(report)));
            return;
        }
        for actor_id in players {
            self.send_to_pc(actor_id, build_round(None));
        }
        self.send_to_gm(build_round(Some(report)));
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

    /// The NPC decisions of `output` to tell the GM now, none while nobody holds the GM claim. An
    /// NPC's is due `NPC_DECISION_COOLDOWN_ROUNDS` after the later of its last act and the last one
    /// told, or at once when it has neither.
    fn take_due_npc_decisions(&mut self, output: &Output) -> Vec<NpcDecision> {
        if self.claims.gm_claim.is_none() {
            return Vec::new();
        }
        let round_index = self.session.world().round_index;
        let mut due_decisions = Vec::new();
        for decision in &output.npc_decisions {
            let npc_decision = &decision.npc_decision;
            let last_reported_round_index = self
                .last_reported_npc_decision_rounds
                .get(&npc_decision.actor_id)
                .copied();
            let last_round_index = last_reported_round_index
                .unwrap_or(0)
                .max(decision.last_act_round);
            let is_due = last_round_index == 0
                || round_index.saturating_sub(last_round_index) >= NPC_DECISION_COOLDOWN_ROUNDS;
            if is_due {
                self.last_reported_npc_decision_rounds
                    .insert(npc_decision.actor_id.clone(), round_index);
                due_decisions.push(npc_decision.clone());
            }
        }
        due_decisions
    }

    pub(super) fn write_digest(&mut self, output: Option<&Output>) {
        let text = self.session.render_digest(output);
        if !text.is_empty() {
            let _ = self.out.write_all(text.as_bytes());
            let _ = self.out.flush();
        }
    }
}
