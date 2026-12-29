//! When the host runs rounds, and what it sends about each one.

use std::io::Write;

use spookery_engine::round::Output;
use spookery_engine::{Reason, Source};

use super::{dispatch, perceive_view, read_clock_unix_secs, Host};
use crate::heartbeat::Pace;
use crate::message_payload;
use crate::protocol::HostPayload;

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
                if let Some(output) = output {
                    self.notify_after_round(&output);
                }
            }
            Err(code) => self.refuse_queue(code),
        }
    }

    /// Run one round for the players present. `None` when it changed nothing.
    pub(crate) fn run_round(&mut self) -> Result<Option<Output>, Reason> {
        let presence = self.claims.build_presence();
        (self.session).run_heartbeat(&presence, read_clock_unix_secs())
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

    pub(super) fn write_digest(&mut self, output: Option<&Output>) {
        let text = self.session.render_digest(output);
        if !text.is_empty() {
            let _ = self.out.write_all(text.as_bytes());
            let _ = self.out.flush();
        }
    }
}
