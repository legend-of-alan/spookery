//! Engine output as message payloads. The one place a `protocol::Refusal` is built.

use crate::protocol::{
    self, ActorSummary, HostPayload, HostStatus, QueuedVerb, RefusedVerb, RoundReport, ShowEffect,
    Speech, StatusPresence,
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

pub(super) fn build_view(view: &engine::View) -> HostPayload {
    HostPayload::ActorView(Box::new(protocol::ActorView {
        viewer_id: view.viewer_id.to_string(),
        area: view.area.clone(),
        position: view.position,
        rotation: view.rotation,
        description: view.description.clone(),
        busy: view.busy.clone(),
        actors: view.actors.clone(),
        notes: view.notes.clone(),
        items: view.items.clone(),
        items_carried: view.items_carried.clone(),
        equipment: view.equipment.clone(),
        meters: view.meters.clone(),
        world_meters: view.world_meters.clone(),
        habits: view.habit_ids.clone(),
        nearby: view.nearby.clone(),
    }))
}

/// What the round behind `output` did, for the GM.
pub(super) fn build_round_report(
    output: &engine::round::Output,
    actors_present: &[ActorId],
) -> RoundReport {
    let rolls = output.reports.iter().filter_map(|report| match report {
        engine::roll::Report::Rolled { roll, .. } => Some(roll.clone()),
        engine::roll::Report::Refused { .. } => None,
    });
    RoundReport {
        player_verbs: output.player_verbs.clone(),
        changed_keys: output.changed_keys.clone(),
        rolls: rolls.collect(),
        dice: output.dice.clone(),
        show_effects: list_show_effects(&output.texts, actors_present),
        refused: (output.reports.iter())
            .filter_map(build_refused_verb)
            .collect(),
        is_engine_habits_only: output.is_engine_habits_only,
    }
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
                    verb_id: intent.as_queued_verb_id().to_string(),
                })
            })
            .collect(),
        actors: (world.list_actor_area_ids())
            .map(|(actor_id, area_id)| ActorSummary {
                id: actor_id.to_string(),
                area_id: area_id.to_string(),
                held_until_ticks: find_hold_end(world, actor_id),
            })
            .collect(),
        is_missed_truncated: false,
    }))
}

/// The world time the GM's hold on `actor_id` ends at, when it is not over.
fn find_hold_end(world: &engine::ecs::World<engine::Save>, actor_id: &ActorId) -> Option<u64> {
    let entity_id = engine::entity::Id::Actor(actor_id.clone());
    let act = world.reader().get::<engine::component::Act>(&entity_id);
    act.find_hold_end(world.world_time)
}
