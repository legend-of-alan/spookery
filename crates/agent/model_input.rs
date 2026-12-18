//! What the model reads of the game: the observation each turn opens with and the result of
//! each tool call, mapped from the host's payloads into the fields the GM uses.

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};

use crate::protocol::{
    self, Audience, CommitPayload, ExitView, HostPayload, ItemStack, MenuRow, MeterView, NoteView,
    PackSummary, Refusal, RefusedVerb, Roll, ShowEffect, Speaker, Speech,
};

/// How much of a place's or a cast member's prose a perceive result keeps, in characters.
const PERCEIVE_BODY_CHARS: usize = 800;

/// The starts of the changed keys that only count acts, which a commit result leaves out.
const ACT_COUNT_KEY_PREFIXES: [&str; 3] = [
    "actor_last_act_round ",
    "actor_idle_acts_this_window ",
    "actor_live_acts_this_window ",
];

/// What the GM can see of the game when a turn starts, sent as the turn's first message on
/// every model call: the menu, the recent tape, the new player lines, the queued verbs, the
/// last commit the model has not read, what started the turn, the actors present, the PCs the
/// round waits for and the world time. Sent from the agent to the model.
#[derive(Serialize)]
pub(crate) struct Observation<'c> {
    pub(crate) menu: &'c [MenuRow],
    pub(crate) tape_lines: &'c [TapeLine],
    pub(crate) new_player_lines: &'c [TapeLine],
    pub(crate) queued_verbs: &'c [QueuedVerbEntry],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_commit: Option<CommitResult>,
    pub(crate) cause: &'c TurnCause,
    pub(crate) actors_present: &'c [String],
    pub(crate) waiting_on: &'c [String],
    #[serde(rename = "world_time")]
    pub(crate) world_time_ticks: u64,
}

impl Observation<'_> {
    /// The observation as the JSON the model reads.
    pub(crate) fn to_json(&self) -> String {
        emit_json(self)
    }
}

/// One reply as the model reads it in a tool result: a view as `perceive` shows it, the kept
/// fields of a `say`, `queued` or `committed` reply, a refusal, and any other reply as sent.
pub(crate) fn emit_tool_result(pack: &PackSummary, payload: HostPayload) -> String {
    let result = match payload {
        HostPayload::View(view) => return emit_json(&PerceiveResult::new(pack, *view)),
        HostPayload::Say(speech) => ToolResult::Say(SayResult::from(speech)),
        HostPayload::Queued {
            actor_id,
            verb_id,
            target,
            ..
        } => ToolResult::Queued(QueuedVerbEntry::new(actor_id, verb_id, target)),
        HostPayload::Committed(commit) => ToolResult::Committed(CommitResult::from(commit)),
        HostPayload::Refused(refusal) => ToolResult::Refused(refusal),
        other => return emit_json(&other),
    };
    emit_json(&result)
}

/// `value` as the JSON the model reads.
fn emit_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("model input json")
}

/// A tool result that answers `say`, `queue` or `end_turn`, or refuses a call, named by its
/// `kind` as the host's reply is. Sent from the agent to the model.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ToolResult {
    Say(SayResult),
    Queued(QueuedVerbEntry),
    Committed(CommitResult),
    Refused(Refusal),
}

/// What started a turn: a player's speech, which the observation shows in
/// `new_player_lines`, a queued verb, or a commit the agent made without `end_turn` that moved
/// the world time, which the observation shows in `last_commit`.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TurnCause {
    Speech,
    QueuedVerb,
    Commit,
}

/// One line the model reads in the observation's `tape_lines` and `new_player_lines`: a line
/// of speech, or a text a rule showed players. `seq` is the `seq` of the message that carried
/// it, which orders the tape and is left out of the JSON. The tape lines also hold text a rule
/// showed, which the session tape does not.
#[derive(Serialize)]
pub(crate) struct TapeLine {
    #[serde(skip)]
    pub(crate) seq: u64,
    from: Author,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<Audience>,
    #[serde(rename = "recipients")]
    recipient_ids: Vec<String>,
    text: String,
}

impl TapeLine {
    /// The speech a message with `seq` carried.
    pub(crate) fn from_speech(seq: u64, speech: Speech) -> Self {
        Self {
            seq,
            from: Author::Speaker(speech.from),
            to: Some(speech.to),
            recipient_ids: speech.recipient_ids,
            text: speech.text,
        }
    }

    /// The text a rule showed, carried by the `committed` reply with `seq`.
    pub(crate) fn from_show_effect(seq: u64, effect: ShowEffect) -> Self {
        Self {
            seq,
            from: Author::Rules,
            to: None,
            recipient_ids: effect.recipient_ids,
            text: effect.text,
        }
    }
}

/// Who a tape line is from: a speaker, written as the wire writes it, or `rules` for a text a
/// rule showed.
enum Author {
    Speaker(Speaker),
    Rules,
}

impl Serialize for Author {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Author::Speaker(speaker) => speaker.serialize(serializer),
            Author::Rules => serializer.serialize_str("rules"),
        }
    }
}

/// A queued verb as the model reads it in the observation's `queued_verbs` and in a `queue`
/// result: who does which verb, and what it is aimed at when the queue named a target.
#[derive(Serialize)]
pub(crate) struct QueuedVerbEntry {
    #[serde(rename = "actor")]
    actor_id: String,
    #[serde(rename = "verb")]
    verb_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
}

impl QueuedVerbEntry {
    /// The verb a `queued` message names.
    pub(crate) fn new(actor_id: String, verb_id: String, target: Option<String>) -> Self {
        Self {
            actor_id,
            verb_id,
            target,
        }
    }
}

impl From<protocol::QueuedVerb> for QueuedVerbEntry {
    /// A verb the first `status` lists, which carries no target.
    fn from(queued: protocol::QueuedVerb) -> Self {
        Self::new(queued.actor_id, queued.verb_id, None)
    }
}

/// A commit as the model reads it in the `end_turn` result and the observation's
/// `last_commit`: the changed keys that are not act counts, the rolls and their dice, the text
/// rules showed players, and the refused verbs. `last_commit` leaves `show_effects` empty,
/// since `tape_lines` already holds them.
#[derive(Serialize)]
pub(crate) struct CommitResult {
    changed_keys: Vec<String>,
    rolls: Vec<Roll>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dice: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    show_effects: Vec<ShowEffect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    refused: Vec<RefusedVerb>,
}

impl CommitResult {
    /// `commit` as `last_commit` shows it, without the text its rules showed.
    pub(crate) fn from_last_commit(commit: CommitPayload) -> Self {
        Self {
            show_effects: Vec::new(),
            ..Self::from(commit)
        }
    }
}

impl From<CommitPayload> for CommitResult {
    fn from(commit: CommitPayload) -> Self {
        let is_act_count =
            |key: &String| (ACT_COUNT_KEY_PREFIXES.iter()).any(|prefix| key.starts_with(prefix));
        Self {
            changed_keys: commit
                .changed_keys
                .into_iter()
                .filter(|key| !is_act_count(key))
                .collect(),
            rolls: commit.rolls,
            dice: commit.dice,
            show_effects: commit.show_effects,
            refused: commit.refused,
        }
    }
}

/// A `say` reply as the model reads it: who spoke, who they addressed, who heard it, and what
/// they said.
#[derive(Serialize)]
struct SayResult {
    from: Speaker,
    to: Audience,
    #[serde(rename = "recipients")]
    recipient_ids: Vec<String>,
    text: String,
}

impl From<Speech> for SayResult {
    fn from(speech: Speech) -> Self {
        Self {
            from: speech.from,
            to: speech.to,
            recipient_ids: speech.recipient_ids,
            text: speech.text,
        }
    }
}

/// A view as `perceive` shows it to the model: who and what is here, the exits, what the
/// viewer carries and wields, what keeps it busy, an NPC's notes (a player's view has none),
/// and the prose of the place and of the viewer and everyone it sees, each cut at the
/// perceive budget.
#[derive(Serialize)]
struct PerceiveResult {
    #[serde(rename = "viewer")]
    viewer_id: String,
    #[serde(rename = "place")]
    place_id: String,
    visible_actors: Vec<String>,
    exits: Vec<ExitResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<Vec<NoteResult>>,
    meters: Vec<MeterView>,
    place_items: Vec<ItemStack>,
    items_carried: Vec<ItemStack>,
    #[serde(rename = "wielded_item", skip_serializing_if = "Option::is_none")]
    wielded_item_id: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    busy: String,
    habits: Vec<String>,
    place_body: String,
    cast: BTreeMap<String, String>,
}

impl PerceiveResult {
    /// `view` with the prose `pack` holds for its place and for the actors in it.
    fn new(pack: &PackSummary, view: protocol::View) -> Self {
        let cut = |body: &String| body.chars().take(PERCEIVE_BODY_CHARS).collect::<String>();
        let cast = std::iter::once(&view.viewer_id)
            .chain(&view.visible_actors)
            .filter_map(|id| Some((id.clone(), cut(pack.cast.get(id)?))))
            .collect();
        let is_npc = pack.control_types.get(&view.viewer_id) != Some(&protocol::ControlType::Pc);
        let notes = view.notes.into_iter().map(NoteResult::from).collect();
        Self {
            place_body: (pack.places.get(&view.position.place_id))
                .map(cut)
                .unwrap_or_default(),
            viewer_id: view.viewer_id,
            place_id: view.position.place_id,
            visible_actors: view.visible_actors,
            exits: view
                .position
                .exits
                .into_iter()
                .map(ExitResult::from)
                .collect(),
            notes: is_npc.then_some(notes),
            meters: view.meters,
            place_items: view.items,
            items_carried: view.items_carried,
            wielded_item_id: view.wielded_item_id,
            busy: view.busy,
            habits: view.habits,
            cast,
        }
    }
}

/// One exit from the viewer's place in a perceive result: the path `travel` takes, its name,
/// where it goes, and whether it is locked.
#[derive(Serialize)]
struct ExitResult {
    #[serde(rename = "path")]
    path_id: String,
    name: String,
    #[serde(rename = "place")]
    place_id: String,
    place_name: String,
    locked: bool,
}

impl From<ExitView> for ExitResult {
    fn from(exit: ExitView) -> Self {
        Self {
            path_id: exit.path_id,
            name: exit.name,
            place_id: exit.place_id,
            place_name: exit.place_name,
            locked: exit.locked,
        }
    }
}

/// One note the viewer reads in a perceive result: who it is for, where it lies when it lies
/// in a place, and its text.
#[derive(Serialize)]
struct NoteResult {
    #[serde(rename = "to")]
    to_ids: Vec<String>,
    #[serde(rename = "place", skip_serializing_if = "Option::is_none")]
    place_id: Option<String>,
    text: String,
}

impl From<NoteView> for NoteResult {
    fn from(note: NoteView) -> Self {
        Self {
            to_ids: note.to_ids,
            place_id: note.place_id,
            text: note.text,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_long_body_is_cut_at_the_budget() {
        let budget = PERCEIVE_BODY_CHARS;
        let pack = PackSummary {
            places: BTreeMap::from([("docks_shop".into(), "Y".repeat(budget + 1))]),
            cast: BTreeMap::from([("aldric".into(), "Z".repeat(budget + 1))]),
            ..PackSummary::default()
        };
        let view = serde_json::from_value(json!({
            "viewer": "mira", "position": {"place": "docks_shop", "name": "Docks Shop"}, "visible_actors": ["aldric", "mira"],
            "notes": [], "items": [], "habits": []
        }))
        .unwrap();
        let seen = emit_tool_result(&pack, HostPayload::View(Box::new(view)));
        for letter in ["Z", "Y"] {
            assert!(seen.contains(&letter.repeat(budget)), "{seen}");
            assert!(!seen.contains(&letter.repeat(budget + 1)), "{seen}");
        }
    }
}
