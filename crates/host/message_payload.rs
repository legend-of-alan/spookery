//! Engine output as message payloads. The one place a `protocol::Refusal` is built.

use crate::protocol::{
    self, CommitPayload, HostPayload, HostStatus, PackSummary, QueuedVerb, Roll, Speech,
    StatusPresence,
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
pub(super) fn build_speech(tape_line: &tape::Line, gm: bool) -> Speech {
    Speech {
        from: tape_line.from.clone(),
        from_name: tape_line.from_name.clone(),
        to: tape_line.to.clone(),
        recipient_ids: if gm {
            tape_line.recipient_ids.clone()
        } else {
            Vec::new()
        },
        text: tape_line.text.clone(),
    }
}

/// The `attempt_outcome` and `refused` payloads of this actor's verbs.
pub(super) fn build_for_attempts(
    reports: &[engine::roll::Report],
    actor_id: &ActorId,
) -> Vec<HostPayload> {
    reports
        .iter()
        .filter_map(|report| match report {
            engine::roll::Report::Rolled { actor_id: id, roll } if id == actor_id => {
                Some(HostPayload::AttemptOutcome {
                    outcome: roll.outcome,
                })
            }
            engine::roll::Report::Refused {
                actor_id: id,
                refusal,
            } if id == actor_id => Some(HostPayload::Refused(build_refusal(refusal))),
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

pub(super) fn build_resume(view: &engine::View) -> HostPayload {
    let actor_id = &view.viewer_id;
    let notes = view
        .notes
        .iter()
        .filter(|note| note.to_ids.iter().any(|to_id| to_id == actor_id.as_str()))
        .cloned()
        .collect();
    HostPayload::Resume { notes }
}

pub(super) fn build_view(view: &engine::View) -> HostPayload {
    HostPayload::View(Box::new(protocol::View {
        viewer_id: view.viewer_id.to_string(),
        position: view.place.clone(),
        description: view.description.clone(),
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
) -> HostPayload {
    let dice = outputs
        .iter()
        .flat_map(|output| output.dice.iter().cloned())
        .collect();
    HostPayload::Committed(CommitPayload {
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
) -> HostPayload {
    HostPayload::Status(Box::new(HostStatus {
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
