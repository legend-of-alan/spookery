//! Readable text for player and GM messages, the picker, and the status and commit replies.

use std::collections::BTreeMap;

use crate::protocol::{
    self, ChangeValue, ChangeView, CommandView, CommitPayload, ExitView, HostMessage, HostPayload,
    HostStatus, ItemStack, MeterView, NoteView, Outcome, PlaceView, RefusedVerb, Roll, ShownText,
    Speaker, Speech,
};

/// The PC picker's heading.
pub(crate) const PC_PICKER_HEADING: &str = "Choose a character";

/// The line under the picker when every PC is held.
pub(crate) const PC_PICKER_NONE_OPEN: &str = "None is free.";

/// One PC of the PC picker: its name as the hello gives it, and its id while nobody holds it.
pub(crate) struct PcPickerRow {
    pub(crate) name: String,
    pub(crate) open_id: Option<String>,
}

impl PcPickerRow {
    /// `Rowan`, or `Rowan (in use)` for a PC someone holds.
    pub(crate) fn render_label(&self) -> String {
        match self.open_id {
            Some(_) => self.name.clone(),
            None => format!("{} (in use)", self.name),
        }
    }
}

/// Every PC a hello lists, open and taken, sorted by label.
pub(crate) fn build_pc_picker_rows(
    open: &[String],
    taken: &[String],
    pc_names: &BTreeMap<String, String>,
) -> Vec<PcPickerRow> {
    let name = |id: &String| pc_names.get(id).cloned().unwrap_or_default();
    let open = open.iter().map(|id| PcPickerRow {
        name: name(id),
        open_id: Some(id.clone()),
    });
    let taken = taken.iter().map(|id| PcPickerRow {
        name: name(id),
        open_id: None,
    });
    let mut rows: Vec<PcPickerRow> = open.chain(taken).collect();
    rows.sort_by_key(PcPickerRow::render_label);
    rows
}

/// The PC picker as the plain surface prints it: the heading, each row, and `None is free.` when every
/// PC is held.
pub(crate) fn render_pc_picker(rows: &[PcPickerRow]) -> String {
    let labels: Vec<String> = rows.iter().map(PcPickerRow::render_label).collect();
    let mut text = format!("{PC_PICKER_HEADING}:\n{}", labels.join("\n"));
    if rows.iter().all(|row| row.open_id.is_none()) {
        text.push('\n');
        text.push_str(PC_PICKER_NONE_OPEN);
    }
    text
}

/// Readable text for one player payload. Empty means print nothing.
pub fn render(payload: &HostPayload) -> String {
    match payload {
        HostPayload::Say(speech) => render_speech(speech),
        HostPayload::Queued { .. } => "Your action is queued.".to_string(),
        HostPayload::AttemptOutcome { outcome } => match outcome {
            Outcome::Success => "Your roll succeeded.".to_string(),
            Outcome::Partial => "Your roll partly succeeded.".to_string(),
            Outcome::Miss => "Your roll missed.".to_string(),
        },
        HostPayload::Text { text } => text.clone(),
        HostPayload::Changes { viewer_id, changes } => render_changes(viewer_id, changes),
        HostPayload::Refused(refusal) => refusal.to_string(),
        HostPayload::View(view) => render_view(view),
        HostPayload::Help { commands } => render_help(commands),
        HostPayload::Map { places } => render_map(places),
        HostPayload::Claimed { scrollback, .. } => render_scrollback(scrollback),
        HostPayload::Hello { .. }
        | HostPayload::Released
        | HostPayload::Presence { .. }
        | HostPayload::Round { .. }
        | HostPayload::Committed(_)
        | HostPayload::Status(_) => String::new(),
    }
}

fn render_speech(speech: &Speech) -> String {
    format!("{}: {}", render_speaker_label(speech), speech.text)
}

/// The name a player reads for who spoke: `You` for a player, else `GM` or the actor's name.
pub(crate) fn render_speaker_label(speech: &Speech) -> &str {
    match &speech.from {
        Speaker::Player(_) => "You",
        Speaker::Gm | Speaker::Npc(_) => render_speaker_name(speech),
    }
}

/// The speech a claim replays, under an `Earlier:` heading.
fn render_scrollback(scrollback: &[Speech]) -> String {
    if scrollback.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = scrollback.iter().map(render_speech).collect();
    format!(
        "Earlier:
{}",
        lines.join(
            "
"
        )
    )
}

/// Turns the messages of one session into readable text for the plain surface. It decides two
/// things for both the plain surface and the window: the blank line between a claim's
/// scrollback and the first live text, and when a view prints.
#[derive(Default)]
pub struct Renderer {
    is_separator_due: bool,
    /// The place of the last view, to tell when a view is news.
    last_place_id: String,
    /// The busy text of the last view, to tell when a view is news.
    last_busy_text: String,
}

impl Renderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Text for this message. Empty means print nothing.
    /// A leading newline is the blank line between the scrollback and the first live text.
    pub fn render(&mut self, message: &HostMessage) -> String {
        let payload = &message.payload;
        let text = if self.should_print(message) {
            render(payload)
        } else {
            String::new()
        };
        if self.take_scrollback_separator(payload, !text.is_empty()) {
            return format!("\n{text}");
        }
        text
    }

    /// Whether this message prints. A view prints when its place or busy text differs from the
    /// last view's, or it answers the player's own command, and every other message prints. It
    /// remembers each view's place and busy text, and forgets them on a claim, so the view after
    /// a claim prints.
    pub(crate) fn should_print(&mut self, message: &HostMessage) -> bool {
        match &message.payload {
            HostPayload::View(view) => {
                let is_new_place = view.position.place_id != self.last_place_id;
                let is_new_busy_text = view.busy != self.last_busy_text;
                self.last_place_id.clone_from(&view.position.place_id);
                self.last_busy_text.clone_from(&view.busy);
                is_new_place || is_new_busy_text || message.reply_to.is_some()
            }
            HostPayload::Claimed { .. } => {
                self.last_place_id.clear();
                self.last_busy_text.clear();
                true
            }
            _ => true,
        }
    }

    /// Whether a blank line goes before this payload's text: true once, for the first payload that
    /// shows text after a claim that carried scrollback. `has_text` says whether this payload
    /// shows any.
    pub(crate) fn take_scrollback_separator(
        &mut self,
        payload: &HostPayload,
        has_text: bool,
    ) -> bool {
        if let HostPayload::Claimed { scrollback, .. } = payload {
            self.is_separator_due = !scrollback.is_empty();
            return false;
        }
        has_text && std::mem::take(&mut self.is_separator_due)
    }
}

pub fn render_view(view: &protocol::View) -> String {
    let protocol::View {
        viewer_id,
        position,
        description,
        actor_names: _,
        busy,
        visible_actors,
        notes,
        items: items_here,
        items_carried,
        wielded_item_id,
        meters,
        world_meters,
        nearby: _,
        habits: _,
    } = view;
    let mut sections = Vec::new();
    if !position.name.is_empty() {
        sections.push(format!("You are in {}.", position.name));
    }
    if !busy.is_empty() {
        sections.push(busy.clone());
    }
    let description = description.trim();
    if !description.is_empty() {
        sections.push(description.to_string());
    }
    if !visible_actors.is_empty() {
        let names = list_actor_ids_and_names(view)
            .map(|(id, name)| if id == viewer_id { "You" } else { name })
            .collect::<Vec<_>>()
            .join(", ");
        sections.push(format!("Here: {names}"));
    }
    sections.extend(render_notes(notes));
    let items_here_lines: Vec<String> = items_here.iter().map(render_item).collect();
    let items_carried_lines: Vec<String> = items_carried
        .iter()
        .map(|item| render_carried_item(item, wielded_item_id.as_ref() == Some(&item.id)))
        .collect();
    for (title, lines) in [
        ("Items here:", items_here_lines),
        ("You carry:", items_carried_lines),
    ] {
        if !lines.is_empty() {
            sections.push(format!("{title}\n{}", lines.join("\n")));
        }
    }
    for (title, meters) in [("Meters:", meters), ("The world:", world_meters)] {
        if !meters.is_empty() {
            let lines: Vec<String> = meters.iter().map(render_meter).collect();
            sections.push(format!("{title}\n{}", lines.join("\n")));
        }
    }
    sections.push(render_exit_section(&position.exits));
    sections.join("\n\n")
}

/// One command per line: `look`, `ask Briar`, or `strike <actor>: Briar, Aldric`.
pub fn render_help(commands: &[CommandView]) -> String {
    let lines: Vec<String> = commands.iter().map(render_command).collect();
    lines.join("\n")
}

fn render_command(command: &CommandView) -> String {
    let id = &command.id;
    if let Some(scope_id) = &command.scope_id {
        let scope_name = command.names.first().unwrap_or(scope_id);
        return format!("{id} {scope_name}");
    }
    if command.target == "none" {
        return id.clone();
    }
    let line = format!("{id} <{}>", command.target);
    if command.names.is_empty() {
        line
    } else {
        format!("{line}: {}", command.names.join(", "))
    }
}

/// One sentence per change it can word, on one line. Other components print nothing.
fn render_changes(viewer_id: &str, changes: &[ChangeView]) -> String {
    let sentences: Vec<String> = changes
        .iter()
        .filter_map(|change| {
            let possessive = render_possessive(viewer_id, change);
            match (
                change.component_id.as_str(),
                as_number(change.after.as_ref()),
            ) {
                ("meter", Some(after)) => {
                    let name = render_meter_name(&change.entry_id, &change.entry_name);
                    Some(format!("{possessive} {name} is now {after}."))
                }
                ("item", Some(_)) => render_item_change(viewer_id, change, changes),
                ("place", _) if !change.entry_name.is_empty() => {
                    Some(format!("{possessive} place is now {}.", change.entry_name))
                }
                _ => None,
            }
        })
        .collect();
    sentences.join(" ")
}

/// A change's value when it is a number: a meter's reading or an item's count.
fn as_number(value: Option<&ChangeValue>) -> Option<i64> {
    value?.as_number()
}

/// A change to what an actor carries or what lies in the viewer's place. A place's change that
/// matches an actor's is told by the actor's sentence.
fn render_item_change(
    viewer_id: &str,
    change: &ChangeView,
    changes: &[ChangeView],
) -> Option<String> {
    let after = as_number(change.after.as_ref())?;
    let lost = after < as_number(change.before.as_ref())?;
    let name = &change.entry_name;
    let other_side = changes.iter().find(|other| {
        other.component_id == "item"
            && other.entry_id == change.entry_id
            && (as_number(other.before.as_ref()).zip(as_number(other.after.as_ref())))
                .is_some_and(|(before, after)| (after < before) != lost)
    });
    let other_is_actor = other_side.map(|other| is_actor(&other.entity_id));
    if !is_actor(&change.entity_id) {
        return match (other_is_actor, lost) {
            (Some(true), _) => None,
            (_, true) => Some(format!("The {name} here is gone.")),
            (_, false) => Some(format!("A {name} turned up here.")),
        };
    }
    let subject_name = if change.entity_id == viewer_id {
        "You"
    } else {
        &change.entity_name
    };
    let possessive = render_possessive(viewer_id, change);
    let sentence = match (lost, other_is_actor) {
        (true, Some(true)) => format!("{subject_name} handed over the {name}."),
        (true, Some(false)) => format!("{subject_name} dropped the {name}."),
        (false, Some(true)) => format!("{subject_name} received the {name}."),
        (false, Some(false)) => format!("{subject_name} picked up the {name}."),
        (true, None) if after == 0 => format!("{possessive} {name} was used up."),
        (true, None) => format!("{possessive} {name} was lost."),
        (false, None) => format!("{possessive} {name} was gained."),
    };
    Some(sentence)
}

/// `Your`, `Briar's`, `Gate Yard's`, `The strain story's` or `The world's`.
fn render_possessive(viewer_id: &str, change: &ChangeView) -> String {
    let name = &change.entity_name;
    if change.entity_id == viewer_id {
        "Your".to_string()
    } else if change.entity_id == "world" {
        "The world's".to_string()
    } else if change.entity_id.starts_with("story:") {
        format!("The {name} story's")
    } else {
        format!("{name}'s")
    }
}

/// Whether a change's entity is an actor: an actor id has no `place:` or `story:` prefix.
fn is_actor(entity_id: &str) -> bool {
    entity_id != "world" && !entity_id.contains(':')
}

/// Each place, then its exits indented under it.
pub fn render_map(places: &[PlaceView]) -> String {
    let mut lines = Vec::new();
    for place in places {
        lines.push(place.name.clone());
        for exit in &place.exits {
            lines.push(format!("  {}", render_exit(exit)));
        }
    }
    lines.join("\n")
}

/// `stairs (locked) — 2 ticks`, or `Docks Street — 0 ticks` for an exit named by where it
/// goes.
pub(crate) fn render_exit(exit: &ExitView) -> String {
    let (name, ticks) = (&exit.name, exit.ticks);
    if exit.locked {
        format!("{name} (locked) — {ticks} ticks")
    } else {
        format!("{name} — {ticks} ticks")
    }
}

/// `Exits:` and one exit per line, or `none`.
fn render_exit_section(exits: &[ExitView]) -> String {
    if exits.is_empty() {
        return "Exits:\nnone".to_string();
    }
    let lines: Vec<String> = exits.iter().map(render_exit).collect();
    format!("Exits:\n{}", lines.join("\n"))
}

/// Each actor `view` shows, as its id and its name.
pub(crate) fn list_actor_ids_and_names(
    view: &protocol::View,
) -> impl Iterator<Item = (&String, &String)> {
    view.visible_actors.iter().zip(&view.actor_names)
}

/// The `Notes:` section, or `None` when it has no lines.
pub(crate) fn render_notes(notes: &[NoteView]) -> Option<String> {
    let lines: Vec<&str> = (notes.iter())
        .map(|note| note.text.trim())
        .filter(|line| !line.is_empty())
        .collect();
    (!lines.is_empty()).then(|| format!("Notes:\n{}", lines.join("\n")))
}

/// `Lamp oil: 4`: the item's name and count.
pub(crate) fn render_item(item: &ItemStack) -> String {
    format!("{}: {}", item.name, item.count)
}

/// `Lamp oil: 1`, or `Lamp oil: 1 (in hand)` when the viewer wields it.
pub(crate) fn render_carried_item(item: &ItemStack, is_wielded: bool) -> String {
    let line = render_item(item);
    if is_wielded {
        format!("{line} (in hand)")
    } else {
        line
    }
}

/// `Health: 8/16`: the meter's name, value and max.
pub(crate) fn render_meter(meter: &MeterView) -> String {
    let name = render_meter_name(&meter.id, &meter.name);
    format!("{name}: {}/{}", meter.value, meter.max)
}

/// The meter's `name`, or its `id` made readable when the pack gives it none.
fn render_meter_name(id: &str, name: &str) -> String {
    if name.is_empty() {
        humanize(id)
    } else {
        name.to_string()
    }
}

/// `docks_shop` becomes "Docks shop".
pub(crate) fn humanize(id: &str) -> String {
    let spaced = id.replace('_', " ");
    let mut chars = spaced.chars();
    let Some(first) = chars.next() else {
        return spaced;
    };
    let mut titled = String::new();
    titled.push(first.to_ascii_uppercase());
    titled.push_str(chars.as_str());
    titled
}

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
            .map(|row| format!("{}: {}", humanize(&row.actor_id), row.verb_id))
            .collect::<Vec<_>>()
            .join("\n");
        format!("Queue:\n{lines}")
    };
    format!("{claimed}\n{queued}")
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
    lines.extend(commit.shown.iter().map(render_shown_text));
    lines.extend(commit.refused.iter().map(render_refused_verb));
    lines.join("\n")
}

/// `Shown to Harbormouse, Rowan: A hail rings across the yard.`
fn render_shown_text(shown_text: &ShownText) -> String {
    let recipients: Vec<String> = shown_text
        .recipient_ids
        .iter()
        .map(|id| humanize(id))
        .collect();
    format!("Shown to {}: {}", recipients.join(", "), shown_text.text)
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

/// What a refusal prints on stderr: the code in raw mode, the sentence in text mode.
pub(crate) fn render_refusal(refusal: &protocol::Refusal, raw: bool) -> String {
    if raw {
        refusal.code.as_str().to_string()
    } else {
        refusal.to_string()
    }
}

/// The name speech shows for who spoke: `GM`, or the speaking actor's name.
fn render_speaker_name(speech: &Speech) -> &str {
    match speech.from {
        Speaker::Gm => "GM",
        Speaker::Player(_) | Speaker::Npc(_) => &speech.from_name,
    }
}

/// Readable text for one GM payload. Empty means print nothing.
pub fn render_gm(payload: &HostPayload) -> String {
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
