//! The GM's tools: what the model may call, how the agent answers each call, and the result
//! the model reads back.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Serialize;
use serde_json::{json, Value};

use crate::observation;
use crate::protocol::{
    self, Audience, ExitSummary, ExitView, HostPayload, ItemStack, MeterView, NoteView,
    PackSummary, PlaceScopeView, Reason, Refusal, Speaker, Speech, CLIENT_SCHEMA,
};
use crate::{Agent, Connection, Model, ToolCall};

/// How much of a place's or a cast member's prose a perceive result keeps, in characters.
const PERCEIVE_BODY_CHARS: usize = 800;

/// The ids of the tools that each send the host command of the same id.
const HOST_COMMAND_IDS: [&str; 3] = ["perceive", "say", "queue"];

/// The tool the agent answers with `commit`.
const END_TURN: &str = "end_turn";

/// The `queue` arguments the model's tool list offers.
const QUEUE_ARG_KEYS: [&str; 3] = ["actor", "verb", "target"];

/// The GM's tools as a chat-completions `tools` list: perceive, say and queue with parameters
/// from the client schema, `queue` offering only `QUEUE_ARG_KEYS`, and end_turn.
pub static TOOLS: LazyLock<Value> = LazyLock::new(|| {
    let schema: Value = serde_json::from_str(CLIENT_SCHEMA).expect("client schema");
    let args = |type_id: &str| &schema["$defs"][type_id];
    let mut queue_args = args("QueueArgs").clone();
    (queue_args["properties"].as_object_mut())
        .expect("queue properties")
        .retain(|key, _| QUEUE_ARG_KEYS.contains(&key.as_str()));
    let [perceive, say, queue] = HOST_COMMAND_IDS;
    json!([
        function(
            perceive,
            "See what one actor sees, or one place, or the whole world, as it is now. `scope` is `{\"actor\": id}`, `{\"place\": id}` or `world`. An actor's result holds `viewer` and its `place`, the `visible_actors` there, and the `exits`, each with the `path` that `travel` takes, its `name`, the `place` and `place_name` it leads to, and whether it is `locked`. `meters` are the viewer's, each with `id`, `name`, `value` and `max`. `place_items` lie in the place and `items_carried` are the viewer's, each with `id`, `count` and `name`, and `wielded_item` is the one it wields. `busy` says what keeps the viewer busy until which tick, to compare with the observation's `world_time`. `wielded_item` and `busy` are left out when there is none, and an item's or meter's `name` is left out when there is none. An NPC's result holds the `notes` it reads, each with who it is `to`, the `place` it lies in (left out when it lies in none) and its `text`. `habits` are the habits it can do, `place_body` is the place's prose and `cast` the prose of each actor here. A place's result holds its `place`, the `actors` there, `place_items`, `place_body` and `cast`, its `meters` when it has any, and every exit in `exits`, even one no actor has found yet. The world's result has the `kind` `world_scope`, the `world_meters`, and `places`, each with its `id`, `name` and every exit in `exits`. Any tool result can instead be `refused`, with a `code` and, when there is one, a `detail`.",
            args("PerceiveArgs"),
        ),
        function(
            say,
            "Speak to everyone (`to` is `session`), to everyone in one place (`{\"place\": id}`), or to one actor (`{\"actor\": id}`). `as` is an NPC's id to speak as that NPC; without `to`, that NPC's place hears it. No game time passes. The result's `kind` is `say`, with `from`, `to`, the `recipients` who heard it and the `text`.",
            args("SayArgs"),
        ),
        function(
            queue,
            "Queue a verb from the menu for an actor, aimed at `target` when the verb needs one. The result's `kind` is `queued`, with the `actor` and `verb` queued and the `target` when there is one, or `refused`.",
            &queue_args,
        ),
        function(
            END_TURN,
            "Commit the queued verbs now as one round, even while `waiting_on` names a player: the engine runs every one. The result's `kind` is `committed`. `changed_keys` names what changed in the state, except the act counts. `rolls` give each attempt's `total`, the `success_at` it needed and its `outcome`, and `dice` shows the faces. `show_effects` are the texts rules showed players, each with its `text` and `recipients`. `refused` lists the verbs that did not happen, with `actor`, `verb`, `code` and, when there is one, a `detail`. `dice`, `show_effects` and `refused` are left out when empty.",
            &json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
    ])
});

/// One chat-completions tool: a function the model may call by `tool_id`, with JSON Schema
/// `parameters`.
pub fn function(tool_id: &str, description: &str, parameters: &Value) -> Value {
    json!({
        "type": "function",
        "function": { "name": tool_id, "description": description, "parameters": parameters }
    })
}

/// Answers `tool_call`: the host's reply to the command it asks for, or the agent's own
/// answer when no command goes out.
pub(crate) async fn call<M: Model, Conn: Connection>(
    agent: &Agent<M, Conn>,
    tool_call: &ToolCall,
) -> graph_flow::Result<String> {
    tracing::debug!(tool_id = %tool_call.tool_id, "tool call");
    let args = match tool_call.arguments.trim() {
        "" => Some(json!({})),
        text => serde_json::from_str(text).ok().filter(Value::is_object),
    };
    let payload = match (tool_call.tool_id.as_str(), args) {
        (tool_id, Some(args)) if HOST_COMMAND_IDS.contains(&tool_id) => {
            agent.send_command(tool_id, args).await?
        }
        (END_TURN, Some(_)) => agent.commit().await?,
        _ => HostPayload::Refused(Reason::Schema.into()),
    };
    Ok(emit_result(&agent.state().pack, payload))
}

/// One reply as the model reads it in a tool result: an actor's view or a place as `perceive`
/// shows it, the kept fields of a `say`, `queued` or `committed` reply, a refusal, and any other
/// reply, such as the world scope, as sent.
pub(crate) fn emit_result(pack: &PackSummary, payload: HostPayload) -> String {
    let result = match payload {
        HostPayload::View(view) => return emit_json(&ActorScope::new(pack, *view)),
        HostPayload::PlaceScope(view) => return emit_json(&PlaceScope::new(pack, view)),
        HostPayload::Say(speech) => Reply::Say(Say::from(speech)),
        HostPayload::Queued {
            actor_id,
            verb_id,
            target,
            ..
        } => Reply::Queued(observation::QueuedVerb::new(actor_id, verb_id, target)),
        HostPayload::Committed(commit) => Reply::Committed(observation::Commit::from(commit)),
        HostPayload::Refused(refusal) => Reply::Refused(refusal),
        other => return emit_json(&other),
    };
    emit_json(&result)
}

/// `value` as the JSON the model reads.
fn emit_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("tool result json")
}

/// A tool result that answers `say`, `queue` or `end_turn`, or refuses a call, named by its
/// `kind` as the host's reply is. Sent from the agent to the model.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Reply {
    Say(Say),
    Queued(observation::QueuedVerb),
    Committed(observation::Commit),
    Refused(Refusal),
}

/// A `say` reply as the model reads it: who spoke, who they addressed, who heard it, and what
/// they said.
#[derive(Serialize)]
struct Say {
    from: Speaker,
    to: Audience,
    #[serde(rename = "recipients")]
    recipient_ids: Vec<String>,
    text: String,
}

impl From<Speech> for Say {
    fn from(speech: Speech) -> Self {
        Self {
            from: speech.from,
            to: speech.to,
            recipient_ids: speech.recipient_ids,
            text: speech.text,
        }
    }
}

/// An actor's view as `perceive` shows it to the model: who and what is here, the exits, what the
/// viewer carries and wields, what keeps it busy, an NPC's notes (a player's view has none),
/// and the prose of the place and of the viewer and everyone it sees, each cut at the
/// perceive budget.
#[derive(Serialize)]
struct ActorScope {
    #[serde(rename = "viewer")]
    viewer_id: String,
    #[serde(rename = "place")]
    place_id: String,
    visible_actors: Vec<String>,
    exits: Vec<ExitSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<Vec<Note>>,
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

impl ActorScope {
    /// `view` with the prose `pack` holds for its place and for the actors in it.
    fn new(pack: &PackSummary, view: protocol::View) -> Self {
        let cast = cut_cast(
            pack,
            std::iter::once(&view.viewer_id).chain(&view.visible_actors),
        );
        let is_npc = pack.control_types.get(&view.viewer_id) != Some(&protocol::ControlType::Pc);
        let notes = view.notes.into_iter().map(Note::from).collect();
        Self {
            place_body: cut_place_body(pack, &view.position.place_id),
            viewer_id: view.viewer_id,
            place_id: view.position.place_id,
            visible_actors: view.visible_actors,
            exits: (view.position.exits.into_iter()).map(drop_ticks).collect(),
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

/// One place as `perceive` shows it to the model: who and what is there, every exit, its meters
/// when it has any, and the prose of the place and of each actor there, each cut at the perceive
/// budget.
#[derive(Serialize)]
struct PlaceScope {
    #[serde(rename = "place")]
    place_id: String,
    #[serde(rename = "actors")]
    actor_ids: Vec<String>,
    exits: Vec<ExitSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    meters: Vec<MeterView>,
    place_items: Vec<ItemStack>,
    place_body: String,
    cast: BTreeMap<String, String>,
}

impl PlaceScope {
    /// `view` with the prose `pack` holds for the place and for the actors in it.
    fn new(pack: &PackSummary, view: PlaceScopeView) -> Self {
        Self {
            place_body: cut_place_body(pack, &view.place_id),
            cast: cut_cast(pack, &view.actor_ids),
            place_id: view.place_id,
            actor_ids: view.actor_ids,
            exits: view.exits,
            meters: view.meters,
            place_items: view.items,
        }
    }
}

/// The first `PERCEIVE_BODY_CHARS` characters of `body`.
fn cut_body(body: &str) -> String {
    body.chars().take(PERCEIVE_BODY_CHARS).collect()
}

/// The prose `pack` holds for the place `place_id`, cut, or empty when it has none, as for a
/// walker's path.
fn cut_place_body(pack: &PackSummary, place_id: &str) -> String {
    (pack.places.get(place_id)).map_or(String::new(), |body| cut_body(body))
}

/// The prose `pack` holds for each of `actor_ids`, cut, by actor id.
fn cut_cast<'p>(
    pack: &PackSummary,
    actor_ids: impl IntoIterator<Item = &'p String>,
) -> BTreeMap<String, String> {
    (actor_ids.into_iter())
        .filter_map(|id| Some((id.clone(), cut_body(pack.cast.get(id)?))))
        .collect()
}

/// `exit` without its ticks, as every perceive result writes exits.
fn drop_ticks(exit: ExitView) -> ExitSummary {
    ExitSummary {
        path_id: exit.path_id,
        name: exit.name,
        place_id: exit.place_id,
        place_name: exit.place_name,
        locked: exit.locked,
    }
}

/// One note the viewer reads in a perceive result: who it is for, where it lies when it lies
/// in a place, and its text.
#[derive(Serialize)]
struct Note {
    #[serde(rename = "to")]
    to_ids: Vec<String>,
    #[serde(rename = "place", skip_serializing_if = "Option::is_none")]
    place_id: Option<String>,
    text: String,
}

impl From<NoteView> for Note {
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
        let seen = emit_result(&pack, HostPayload::View(Box::new(view)));
        for letter in ["Z", "Y"] {
            assert!(seen.contains(&letter.repeat(budget)), "{seen}");
            assert!(!seen.contains(&letter.repeat(budget + 1)), "{seen}");
        }
    }
}
