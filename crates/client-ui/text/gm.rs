//! Readable text for the GM: its payloads, the status reply and the commit reply.

use super::{humanize, render_speaker_name, render_view};
use crate::protocol::{CommitPayload, HostPayload, HostStatus, RefusedVerb, Roll, ShowEffect};

/// The line `spook gm` prints before the messages it missed when older ones were dropped.
pub const DROPPED_MISSED_MESSAGES: &str = "Older missed messages were dropped.";

pub fn render_status(status: &HostStatus) -> String {
    let present = &status.presence.actors_present;
    let claimed = if present.is_empty() {
        "Claimed PCs: none".to_string()
    } else {
        let names = present
            .iter()
            .map(|id| humanize(id))
            .collect::<Vec<_>>()
            .join(", ");
        format!("Claimed PCs: {names}")
    };
    let queued = if status.queued.is_empty() {
        "Queue: empty".to_string()
    } else {
        let lines = status
            .queued
            .iter()
            .map(|queued_verb| {
                format!(
                    "{}: {}",
                    humanize(&queued_verb.actor_id),
                    queued_verb.verb_id
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!("Queue:\n{lines}")
    };
    if status.waiting_on.is_empty() {
        return format!("{claimed}\n{queued}");
    }
    let names: Vec<String> = status.waiting_on.iter().map(|id| humanize(id)).collect();
    format!("{claimed}\n{queued}\nWaiting on: {}", names.join(", "))
}

/// What a commit changed, then each roll and dice line, each text it showed and each verb it
/// refused. The reply is the one place a GM sees this commit's rolls, texts and refusals.
fn render_commit(commit: &CommitPayload) -> String {
    let mut lines = vec![if commit.changed_keys.is_empty() {
        "Nothing changed.".to_string()
    } else {
        format!("Changed:\n{}", commit.changed_keys.join("\n"))
    }];
    lines.extend(commit.rolls.iter().map(render_roll));
    lines.extend(commit.dice.iter().map(|line| format!("dice {line}")));
    lines.extend(commit.show_effects.iter().map(render_show_effect));
    lines.extend(commit.refused.iter().map(render_refused_verb));
    lines.join("\n")
}

/// `Shown to Harbormouse, Rowan: A hail rings across the yard.`
fn render_show_effect(show_effect: &ShowEffect) -> String {
    let recipients: Vec<String> = show_effect
        .recipient_ids
        .iter()
        .map(|id| humanize(id))
        .collect();
    format!("Shown to {}: {}", recipients.join(", "), show_effect.text)
}

/// `Refused: Harbormouse strike, NOT_IN_SPEC`, with the detail after another comma.
fn render_refused_verb(refused_verb: &RefusedVerb) -> String {
    let RefusedVerb {
        actor_id,
        verb_id,
        refusal,
    } = refused_verb;
    let detail = (refusal.detail.as_ref()).map_or(String::new(), |detail| format!(", {detail}"));
    let actor_name = humanize(actor_id);
    format!(
        "Refused: {actor_name} {verb_id}, {}{detail}",
        refusal.code.as_str()
    )
}

/// Readable text for one GM payload. Empty means print nothing.
pub fn render(payload: &HostPayload) -> String {
    match payload {
        HostPayload::Say(speech) => format!("{}: {}", render_speaker_name(speech), speech.text),
        HostPayload::Queued {
            actor_id, verb_id, ..
        } => {
            format!("{} queued: {verb_id}", humanize(actor_id))
        }
        HostPayload::Status(status) => render_status(status),
        HostPayload::View(view) => render_view(view),
        HostPayload::Committed(commit) => render_commit(commit),
        HostPayload::Hello { .. }
        | HostPayload::Claimed { .. }
        | HostPayload::Released
        | HostPayload::Presence { .. }
        | HostPayload::Refused(_)
        | HostPayload::Round { .. }
        | HostPayload::AttemptOutcome { .. }
        | HostPayload::Text { .. }
        | HostPayload::Changes { .. }
        | HostPayload::Help { .. }
        | HostPayload::Map { .. } => String::new(),
    }
}

pub fn render_roll(roll: &Roll) -> String {
    let Roll {
        total,
        success_at,
        outcome,
    } = roll;
    format!("Roll: {total} vs {success_at}, {}", outcome.as_str())
}
