//! The GM's tools: what the model may call, how the agent answers each call, and the result
//! the model reads back.

use std::sync::LazyLock;

use serde_json::{json, Value};

use crate::model_input;
use crate::protocol::{HostPayload, Reason, CLIENT_SCHEMA};
use crate::{Agent, Connection, Model, ToolCall};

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
            "See what one actor sees now. `as` is the actor's id. The result holds `viewer` and its `place`, the `visible_actors` there, and the `exits`, each with the `path` that `travel` takes, its `name`, the `place` and `place_name` it leads to, and whether it is `locked`. `meters` are the viewer's, each with `id`, `name`, `value` and `max`. `place_items` lie in the place and `items_carried` are the viewer's, each with `id`, `count` and `name`, and `wielded_item` is the one it wields. `busy` says what keeps the viewer busy until which tick, to compare with the observation's `world_time`. `wielded_item` and `busy` are left out when there is none, and an item's or meter's `name` is left out when there is none. An NPC's result holds the `notes` it reads, each with who it is `to`, the `place` it lies in (left out when it lies in none) and its `text`. `habits` are the habits it can do, `place_body` is the place's prose and `cast` the prose of each actor here. Any tool result can instead be `refused`, with a `code` and, when there is one, a `detail`.",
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
    Ok(model_input::emit_tool_result(&agent.state().pack, payload))
}
