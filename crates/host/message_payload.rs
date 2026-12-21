//! Engine output as message payloads. The one place a `protocol::Refusal` is built.

use crate::protocol::{
    self, ActorSummary, CommitPayload, HostPayload, HostStatus, PackSummary, QueuedVerb,
    RefusedVerb, Roll, ShowEffect, Speech, StatusPresence,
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
                ..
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

pub(super) fn build_view(view: &engine::View) -> HostPayload {
    HostPayload::ActorView(Box::new(protocol::ActorView {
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

/// The GM's reply to a commit, over every round it played. `journal_path` is the last round's
/// that wrote the journal, or none when no round did.
pub(super) fn build_committed(
    state_rev: u64,
    actors_present: &[ActorId],
    outputs: &[engine::round::Output],
) -> HostPayload {
    let journal_path =
        (outputs.iter().rev()).find_map(|output| output.commit.as_ref()?.journal_path.clone());
    let mut changed_keys: Vec<String> = Vec::new();
    for key in outputs.iter().flat_map(|output| &output.changed_keys) {
        if !changed_keys.contains(key) {
            changed_keys.push(key.clone());
        }
    }
    let reports = outputs.iter().flat_map(|output| &output.reports);
    HostPayload::Committed(CommitPayload {
        state_rev,
        changed_keys,
        journal_path,
        rolls: list_rolls(reports.clone()).cloned().collect(),
        dice: (outputs.iter())
            .flat_map(|output| output.dice.iter().cloned())
            .collect(),
        show_effects: (outputs.iter())
            .flat_map(|output| list_show_effects(&output.texts, actors_present))
            .collect(),
        refused: reports.filter_map(build_refused_verb).collect(),
    })
}

/// One round's `show` effects that reached a claimed actor, each once with everyone who got
/// it, in the order they were first shown.
fn list_show_effects(
    texts: &[engine::RecipientText],
    actors_present: &[ActorId],
) -> Vec<ShowEffect> {
    let mut show_effects: Vec<ShowEffect> = Vec::new();
    let claimed_texts =
        (texts.iter()).filter(|recipient_text| actors_present.contains(&recipient_text.actor_id));
    for recipient_text in claimed_texts {
        let recipient_id = recipient_text.actor_id.to_string();
        match (show_effects.iter_mut()).find(|effect| effect.text == recipient_text.text) {
            Some(effect) if effect.recipient_ids.contains(&recipient_id) => {}
            Some(effect) => effect.recipient_ids.push(recipient_id),
            None => show_effects.push(ShowEffect {
                text: recipient_text.text.clone(),
                recipient_ids: vec![recipient_id],
            }),
        }
    }
    show_effects
}

/// The texts one round showed `viewer_id`, each once, in the order shown. These are the
/// `text` messages that player gets, and `list_show_effects` lists the same texts for the GM.
pub(super) fn list_viewer_texts(
    texts: &[engine::RecipientText],
    viewer_id: &ActorId,
) -> Vec<String> {
    let mut texts_for_viewer = Vec::new();
    for engine::RecipientText { actor_id, text } in texts {
        if actor_id == viewer_id && !texts_for_viewer.contains(text) {
            texts_for_viewer.push(text.clone());
        }
    }
    texts_for_viewer
}

fn build_refused_verb(report: &engine::roll::Report) -> Option<RefusedVerb> {
    match report {
        engine::roll::Report::Refused {
            actor_id,
            verb_id,
            refusal,
        } => Some(RefusedVerb {
            actor_id: actor_id.to_string(),
            verb_id: verb_id.clone(),
            refusal: build_refusal(refusal),
        }),
        engine::roll::Report::Rolled { .. } => None,
    }
}

pub(super) fn build_status(
    world: &engine::ecs::World<engine::Save>,
    presence: &Presence,
    queued: &[Intent],
    waiting_on: &[ActorId],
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
        world_time: world.world_time,
        round_index: world.round_index,
        state_rev: world.state_rev,
        pack_rev: world.pack_rev.clone(),
        last_round_at: world.last_round_at.clone(),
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
        actors: (world.list_actor_positions())
            .map(|(actor_id, position)| ActorSummary {
                id: actor_id.to_string(),
                place_id: position.to_string(),
            })
            .collect(),
        waiting_on: waiting_on.iter().map(ActorId::to_string).collect(),
        pack: Some(pack),
        is_missed_truncated: false,
    }))
}
