//! The GM's tools: what the model may call, how the agent answers each call, and the result
//! the model reads back.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Serialize;
use serde_json::{json, Value};

use crate::protocol::{
    self, HostPayload, ItemStack, MeterView, NoteView, PackSummary, Reason, CLIENT_SCHEMA,
};
use crate::{Agent, Connection, Model, ToolCall};

/// How much of a place's or a cast member's prose a perceive result keeps, in characters.
const PERCEIVE_BODY_CHARS: usize = 800;

/// The ids of the tools that each send the host command of the same id.
const HOST_COMMAND_IDS: [&str; 3] = ["perceive", "say", "queue"];

/// The tool the agent answers with `commit`.
const END_TURN: &str = "end_turn";

/// The GM's tools as a chat-completions `tools` list: perceive, say and queue with parameters
/// from the client schema, and end_turn.
pub static TOOLS: LazyLock<Value> = LazyLock::new(|| {
    let schema: Value = serde_json::from_str(CLIENT_SCHEMA).expect("client schema");
    let args = |type_id: &str| &schema["$defs"][type_id];
    let [perceive, say, queue] = HOST_COMMAND_IDS;
    json!([
        function(
            perceive,
            "See what one actor sees now: where they are, who is there, what they carry and the notes they read. `as` is the actor's id.",
            args("PerceiveArgs"),
        ),
        function(
            say,
            "Speak to everyone (`to` is `session`), to everyone in one place (`{\"place\": id}`), or to one actor (`{\"actor\": id}`). `as` is an NPC's id to speak as that NPC; without `to`, that NPC's place hears it. No game time passes.",
            args("SayArgs"),
        ),
        function(
            queue,
            "Queue a verb from the menu for an actor. The host answers queued or refused.",
            args("QueueArgs"),
        ),
        function(
            END_TURN,
            "Commit the queued verbs as one round: the engine runs every one and answers with the rolls, the text rules showed players, and any refused verbs.",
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
        (END_TURN, Some(_)) => match agent.commit_queued_verbs().await? {
            Some(payload) => payload,
            None => return Ok("nothing is queued, so there is no round to commit".into()),
        },
        _ => HostPayload::Refused(Reason::Schema.into()),
    };
    Ok(render_result(&agent.state().pack, payload))
}

/// One reply as the model reads it in a tool result: the payload as sent, but for a view.
fn render_result(pack: &PackSummary, payload: HostPayload) -> String {
    let HostPayload::View(view) = payload else {
        return serde_json::to_string(&payload).expect("host reply");
    };
    let cut = |body: &String| body.chars().take(PERCEIVE_BODY_CHARS).collect::<String>();
    let cast = std::iter::once(&view.viewer_id)
        .chain(&view.visible_actors)
        .filter_map(|id| Some((id.clone(), cut(pack.cast.get(id)?))))
        .collect();
    let npc = pack.control_types.get(&view.viewer_id) != Some(&protocol::ControlType::Pc);
    let result = PerceiveResult {
        place_body: pack
            .places
            .get(&view.position.place_id)
            .map(cut)
            .unwrap_or_default(),
        viewer_id: view.viewer_id,
        place_id: view.position.place_id,
        visible_actors: view.visible_actors,
        notes: npc.then_some(view.notes),
        meters: view.meters,
        items: view.items,
        habits: view.habits,
        cast,
    };
    serde_json::to_string(&result).expect("perceive result")
}

/// A view as `perceive` shows it to the model: who and what is here, an NPC's notes (a
/// player's view has none), and the prose of the place and of the viewer and everyone it sees,
/// each cut at the perceive budget.
#[derive(Serialize)]
struct PerceiveResult {
    #[serde(rename = "viewer")]
    viewer_id: String,
    #[serde(rename = "place")]
    place_id: String,
    visible_actors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<Vec<NoteView>>,
    meters: Vec<MeterView>,
    items: Vec<ItemStack>,
    habits: Vec<String>,
    place_body: String,
    cast: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No pack's prose runs past the perceive budget, so no scenario reaches the cut.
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
        let seen = render_result(&pack, HostPayload::View(Box::new(view)));
        for letter in ["Z", "Y"] {
            assert!(seen.contains(&letter.repeat(budget)), "{seen}");
            assert!(!seen.contains(&letter.repeat(budget + 1)), "{seen}");
        }
    }
}
