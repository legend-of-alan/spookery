//! Engine output as message bodies. The one place a `protocol::Refusal` is built.

use super::claims::Claim;
use crate::protocol::{
    self, CommitBody, HostStatus, PackSummary, QueuedVerb, Roll, ServerBody, Speech, StatusPresence,
};
use spookery_engine::{self as engine, tape, ActorId, Intent, Presence};

/// A verb the gate or a round refused. Its `detail` is the meter or item id, or the
/// sentence a locked exit shows.
pub(super) fn build_refusal(refusal: &engine::Refusal) -> protocol::Refusal {
    protocol::Refusal {
        code: protocol::Code::Known(refusal.code),
        detail: refusal.detail.clone(),
    }
}

/// One line of speech as a connection hears it. Only the GM's copy lists the recipients.
pub(super) fn build_speech(tape: &tape::Record, gm: bool) -> Speech {
    Speech {
        from: tape.from.clone(),
        from_name: tape.from_name.clone(),
        to: tape.to.clone(),
        recipient_ids: if gm {
            tape.recipient_ids.clone()
        } else {
            Vec::new()
        },
        text: tape.text.clone(),
    }
}

/// The reply to a claim: the PC, its token, the round and tick of `now`, `scrollback`, and the
/// messages `claim` kept after `last_seq`.
pub(super) fn build_claim_reply(
    now: &engine::ecs::World<engine::Save>,
    claim: &Claim,
    scrollback: &[tape::Record],
    last_seq: u64,
) -> ServerBody {
    let (missed_messages, is_missed_truncated) = claim.list_messages_after(last_seq);
    ServerBody::Claimed {
        actor_id: claim.actor_id.to_string(),
        token: claim.token.clone(),
        round_index: now.round_index,
        world_time: now.world_time,
        scrollback: scrollback
            .iter()
            .map(|tape| build_speech(tape, false))
            .collect(),
        missed_messages,
        is_missed_truncated,
    }
}

/// The `attempt_outcome` and `refused` bodies of this actor's verbs.
pub(super) fn build_for_attempts(
    reports: &[engine::roll::Report],
    actor_id: &ActorId,
) -> Vec<ServerBody> {
    reports
        .iter()
        .filter_map(|report| match report {
            engine::roll::Report::Rolled { actor_id: id, roll } if id == actor_id => {
                Some(ServerBody::AttemptOutcome {
                    outcome: roll.outcome,
                })
            }
            engine::roll::Report::Refused {
                actor_id: id,
                refusal,
            } if id == actor_id => Some(ServerBody::Refused(build_refusal(refusal))),
            _ => None,
        })
        .collect()
}

fn list_rolls<'a>(
    reports: impl IntoIterator<Item = &'a engine::roll::Report>,
) -> impl Iterator<Item = &'a Roll> {
    reports.into_iter().filter_map(|report| match report {
        engine::roll::Report::Rolled { roll: out, .. } => Some(out),
        engine::roll::Report::Refused { .. } => None,
    })
}

pub(super) fn build_resume(view: &engine::View) -> ServerBody {
    let actor_id = &view.viewer_id;
    let notes = view
        .notes
        .iter()
        .filter(|note| note.to_ids.iter().any(|to_id| to_id == actor_id.as_str()))
        .cloned()
        .collect();
    ServerBody::Resume { notes }
}

pub(super) fn build_view(view: &engine::View) -> ServerBody {
    ServerBody::View(Box::new(protocol::View {
        viewer_id: view.viewer_id.to_string(),
        position: view.place.clone(),
        body: view.place_prose.clone(),
        actor_names: view.actor_names.clone(),
        busy: view.busy.clone(),
        visible_actors: view
            .visible_actor_ids
            .iter()
            .map(ActorId::to_string)
            .collect(),
        notes: view.notes.clone(),
        items: view.items.clone(),
        items_carried: view.items_carried.clone(),
        wielded_item_id: view.wielded_item_id.clone(),
        meters: view.meters.clone(),
        world_meters: view.world_meters.clone(),
        habits: view.habit_ids.clone(),
        nearby: view.nearby.clone(),
    }))
}

pub(super) fn build_committed(
    state_rev: u64,
    changed_keys: &[String],
    journal_path: Option<&str>,
    outputs: &[engine::round::Output],
) -> ServerBody {
    let dice = outputs
        .iter()
        .flat_map(|output| output.dice.iter().cloned())
        .collect();
    ServerBody::Committed(CommitBody {
        state_rev,
        changed_keys: changed_keys.to_vec(),
        journal_path: journal_path.map(str::to_string),
        rolls: list_rolls(outputs.iter().flat_map(|output| &output.reports))
            .cloned()
            .collect(),
        dice,
    })
}

pub(super) fn build_status(
    now: &engine::ecs::World<engine::Save>,
    presence: &Presence,
    queued: &[Intent],
    pack: PackSummary,
) -> ServerBody {
    ServerBody::Status(Box::new(HostStatus {
        presence: StatusPresence {
            players: presence.players,
            actors_present: presence
                .actors_present
                .iter()
                .map(ActorId::to_string)
                .collect(),
        },
        world_time: now.world_time,
        round_index: now.round_index,
        state_rev: now.state_rev,
        pack_rev: now.pack_rev.clone(),
        last_round_at: now.last_round_at.clone(),
        queued: queued
            .iter()
            .filter_map(|intent| {
                Some(QueuedVerb {
                    id: intent.id.clone(),
                    actor_id: intent.actor_id.as_ref()?.to_string(),
                    verb_id: intent.verb_id.clone(),
                })
            })
            .collect(),
        pack,
    }))
}
