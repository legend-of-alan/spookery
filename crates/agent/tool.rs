//! The GM's tools: what the model may call, how the agent answers each call, and the result
//! the model reads back.

mod perceive;

use std::sync::LazyLock;

use serde::Serialize;
use serde_json::{json, Value};

use crate::observation;
use crate::protocol::{
    Audience, HostPayload, PackSummary, Reason, Refusal, Speaker, Speech, CLIENT_SCHEMA,
};
use crate::{Agent, Connection, Error, Model, ToolCall};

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
        build_function(
            perceive,
            "See what one actor sees, or one area, or the whole world, as it is now. `scope` is `{\"actor\": id}`, `{\"area\": id}` or `world`. An actor's result holds `viewer`, its `area`, its `position` as `[x, y, elevation]` and its `rotation`, the way it faces, such as `n` or `se`. `x` grows east and `y` grows south. `actors` are everyone there, the viewer too, each with `id`, `name`, `position` and `rotation`. `exits` each have the `id` that `travel` takes, a `name`, the `tile` to stand on to take it, the `area` and `area_name` it leads to, and whether it is `locked`. `meters` are the viewer's, each with `id`, `name`, `value` and `max`. `area_items` lie in the area, each on its `tile`, and `items_carried` are the viewer's, each with `id`, `count` and `name`, and `equipment` names the one equipped in each slot. `busy` says what keeps the viewer busy until which tick, to compare with the observation's `world_time`. `equipment` and `busy` are left out when there is none, and an item's or meter's `name` is left out when there is none. An NPC's result holds the `notes` it reads, each with who it is `to`, the `area` it lies in (left out when it lies in none) and its `text`. `habits` are the habits it can do, `area_description` is the area's prose and `cast` the prose of each actor here. An area's result holds its `area`, the `actors` there, `area_items`, `area_description` and `cast`, its `meters` when it has any, its `gm_notes` when it has some, and every exit in `exits`, even one not yet revealed to any actor. `gm_notes` are staging for you alone: play them out in the fiction, and never read them to players. The world's result has the `kind` `world_view`, the `world_meters`, and `areas`, each with its `id`, `name` and every exit in `exits`. Any tool result can instead be `refused`, with a `code` and, when there is one, a `detail`.",
            args("PerceiveArgs"),
        ),
        build_function(
            say,
            "Speak to everyone (`to` is `session`), to everyone in one area (`{\"area\": id}`), or to one actor (`{\"actor\": id}`). `as` is an NPC's id to speak as that NPC; without `to`, that NPC's area hears it. No game time passes. The result's `kind` is `say`, with `from`, `to`, the `recipients` who heard it and the `text`.",
            args("SayArgs"),
        ),
        build_function(
            queue,
            "Queue a verb from the menu for an actor, aimed at `target` when the verb needs one. The result's `kind` is `queued`, with the `actor` and `verb` queued and the `target` when there is one, or `refused`.",
            &queue_args,
        ),
        build_function(
            END_TURN,
            "Commit the queued verbs now as one round, even while `waiting_on` names a player: the engine runs every one. The result's `kind` is `committed`. `changed_keys` names what changed in the state, except the act counts. `rolls` give each attempt's `total`, the `success_at` it needed and its `outcome`, and `dice` shows the faces. `show_effects` are the texts rules showed players, each with its `text` and `recipients`. `refused` lists the verbs that did not happen, with `actor`, `verb`, `code` and, when there is one, a `detail`. `dice`, `show_effects` and `refused` are left out when empty.",
            &json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
    ])
});

/// One chat-completions tool: a function the model may call by `tool_id`, with JSON Schema
/// `parameters`.
pub fn build_function(tool_id: &str, description: &str, parameters: &Value) -> Value {
    json!({
        "type": "function",
        "function": { "name": tool_id, "description": description, "parameters": parameters }
    })
}

/// Answers `tool_call`: the host's reply to the command it asks for, or the agent's own
/// answer when no command goes out.
pub(crate) async fn handle<M: Model, Conn: Connection>(
    agent: &Agent<M, Conn>,
    tool_call: &ToolCall,
) -> Result<String, Error> {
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

/// One reply as the model reads it in a tool result: an actor's view or an area as `perceive`
/// shows it, the kept fields of a `say`, `queued` or `committed` reply, a refusal, and any other
/// reply, such as the world view, as sent.
pub(crate) fn emit_result(pack: &PackSummary, payload: HostPayload) -> String {
    let result = match payload {
        HostPayload::ActorView(view) => return emit_json(&perceive::ActorReply::new(pack, *view)),
        HostPayload::AreaView(view) => return emit_json(&perceive::AreaReply::new(pack, view)),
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
