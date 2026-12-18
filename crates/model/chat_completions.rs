//! The chat-completions codec: the request body a model call sends, and the tool calls and
//! token counts its reply brings. A tool call's `function.name` key holds the tool's id.

use serde_json::{json, Value};

use spookery_agent::model::{self, CompletionError, ToolCall};

/// The request body: the conversation as `messages`, `model`, `stream` and `tools`, and when
/// `forced_tool_id` is given, a `tool_choice` that makes the model call that tool.
pub fn render_request(
    model_id: &str,
    conversation: &[model::Message],
    tools: &Value,
    forced_tool_id: Option<&str>,
) -> Value {
    let messages: Vec<Value> = conversation
        .iter()
        .map(|message| match message {
            model::Message::System { content } => json!({ "role": "system", "content": content }),
            model::Message::User { content } => json!({ "role": "user", "content": content }),
            model::Message::Assistant { tool_calls } => {
                let calls: Vec<Value> = tool_calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id": call.id,
                            "type": "function",
                            "function": { "name": call.tool_id, "arguments": call.arguments }
                        })
                    })
                    .collect();
                json!({ "role": "assistant", "content": null, "tool_calls": calls })
            }
            model::Message::Tool {
                tool_call_id,
                content,
            } => json!({ "role": "tool", "tool_call_id": tool_call_id, "content": content }),
        })
        .collect();
    let mut body = json!({
        "messages": messages,
        "model": model_id,
        "stream": false,
        "tools": tools
    });
    if let Some(tool_id) = forced_tool_id {
        body["tool_choice"] = json!({ "type": "function", "function": { "name": tool_id } });
    }
    body
}

/// A chat-completions reply as `http_model` reads it for a model call: its tool calls in
/// order, and the token counts it reported.
#[derive(Debug, PartialEq)]
pub struct Reply {
    pub tool_calls: Vec<ToolCall>,
    pub usage: Usage,
}

/// The token counts in a reply's `usage`. Each is `None` when the reply leaves it out.
#[derive(Debug, Default, PartialEq)]
pub struct Usage {
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    /// `usage.prompt_tokens_details.cached_tokens`: prompt tokens the provider had cached.
    pub cached_tokens: Option<u64>,
    /// `usage.completion_tokens_details.reasoning_tokens`: completion tokens spent reasoning.
    pub reasoning_tokens: Option<u64>,
}

/// Read a chat-completions reply: its tool calls in order, none when it has none. A call
/// without an id gets `call_<index>`, and arguments that are not a string keep their JSON
/// text, so the agent answers them itself.
pub fn parse_reply(text: &str) -> Result<Reply, CompletionError> {
    let reply_lacks =
        |field: &str| CompletionError::InvalidReply(format!("the reply has no {field}"));
    let value: Value =
        serde_json::from_str(text).map_err(|err| CompletionError::InvalidReply(err.to_string()))?;
    let message = value
        .get("choices")
        .and_then(|choices| choices.get(0))
        .ok_or_else(|| reply_lacks("choices"))?
        .get("message")
        .ok_or_else(|| reply_lacks("message in its first choice"))?;
    let count = |pointer: &str| value.pointer(pointer).and_then(Value::as_u64);
    let usage = Usage {
        prompt_tokens: count("/usage/prompt_tokens"),
        completion_tokens: count("/usage/completion_tokens"),
        cached_tokens: count("/usage/prompt_tokens_details/cached_tokens"),
        reasoning_tokens: count("/usage/completion_tokens_details/reasoning_tokens"),
    };
    let calls = match message.get("tool_calls") {
        None | Some(Value::Null) => &[][..],
        Some(calls) => calls
            .as_array()
            .ok_or_else(|| reply_lacks("tool_calls list"))?,
    };
    let tool_calls = calls
        .iter()
        .enumerate()
        .map(|(index, call)| {
            let function = call
                .get("function")
                .ok_or_else(|| reply_lacks("function in a tool call"))?;
            let tool_id = function.get("name").and_then(Value::as_str);
            let arguments = match function.get("arguments") {
                Some(Value::String(text)) => text.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            Ok(ToolCall {
                id: call
                    .get("id")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("call_{index}"), str::to_string),
                tool_id: tool_id
                    .ok_or_else(|| reply_lacks("function name in a tool call"))?
                    .to_string(),
                arguments,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(Reply { tool_calls, usage })
}

#[cfg(test)]
mod tests {
    use super::*;
    use spookery_agent::TOOLS;
    use spookery_protocol::CLIENT_SCHEMA;

    #[test]
    fn the_tools_are_the_gm_commands_and_end_turn_with_schema_parameters_and_none_is_forced() {
        let body = render_request("grok-test", &[], &TOOLS, None);
        assert!(body.get("tool_choice").is_none(), "{body}");
        let tools = body["tools"].as_array().unwrap();
        let tool_ids: Vec<&str> = tools
            .iter()
            .map(|tool| tool["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(tool_ids, ["perceive", "say", "queue", "end_turn"]);
        let schema: Value = serde_json::from_str(CLIENT_SCHEMA).unwrap();
        for (tool, args) in tools.iter().zip(["PerceiveArgs", "SayArgs"]) {
            assert_eq!(tool["function"]["parameters"], schema["$defs"][args]);
        }
        let queue = &tools[2]["function"]["parameters"];
        let queue_args = &schema["$defs"]["QueueArgs"];
        for (key, property) in queue["properties"].as_object().unwrap() {
            assert_eq!(property, &queue_args["properties"][key], "{key}");
        }
        assert_eq!(queue["required"], queue_args["required"]);
        assert!(!body.to_string().contains("$ref"), "{body}");
        assert_eq!(body["stream"], false);
        assert_eq!(body["model"], "grok-test");
    }

    #[test]
    fn the_system_text_leads_and_each_tool_call_is_echoed_and_answered_by_its_id() {
        let call = ToolCall {
            id: "call_7".into(),
            tool_id: "say".into(),
            arguments: r#"{"to":"session","text":"hi"}"#.into(),
        };
        let messages = [
            model::Message::System {
                content: "you are the GM".into(),
            },
            model::Message::User {
                content: "the session is quiet".into(),
            },
            model::Message::Assistant {
                tool_calls: vec![call],
            },
            model::Message::Tool {
                tool_call_id: "call_7".into(),
                content: "said".into(),
            },
        ];
        let body = render_request("grok-test", &messages, &TOOLS, None);
        assert_eq!(
            body["messages"],
            json!([
                { "role": "system", "content": "you are the GM" },
                { "role": "user", "content": "the session is quiet" },
                { "role": "assistant", "content": null, "tool_calls": [{
                    "id": "call_7",
                    "type": "function",
                    "function": { "name": "say", "arguments": r#"{"to":"session","text":"hi"}"# }
                }] },
                { "role": "tool", "tool_call_id": "call_7", "content": "said" }
            ])
        );
    }

    #[test]
    fn prose_without_a_tool_call_means_done() {
        let text = r#"{"choices":[{"message":{"role":"assistant","content":"hello"}}]}"#;
        let reply = parse_reply(text).unwrap();
        assert_eq!(reply.tool_calls, []);
        assert_eq!(reply.usage, Usage::default());
        assert!(parse_reply("not json").is_err());
        let no_choices = CompletionError::InvalidReply("the reply has no choices".into());
        assert_eq!(parse_reply("{}"), Err(no_choices));
    }

    #[test]
    fn tool_calls_keep_their_order_ids_and_raw_arguments() {
        let text = r#"{"choices":[{"message":{"role":"assistant","tool_calls":[
            {"id":"a","type":"function","function":{"name":"queue","arguments":"{\"actor\":\"mira\",\"verb\":\"wait\"}"}},
            {"type":"function","function":{"name":"end_turn","arguments":{}}},
            {"id":"c","type":"function","function":{"name":"perceive","arguments":"not json"}}
        ]}}],"usage":{"prompt_tokens":812,"completion_tokens":64,
            "prompt_tokens_details":{"cached_tokens":512},
            "completion_tokens_details":{"reasoning_tokens":20}}}"#;
        let Reply { tool_calls, usage } = parse_reply(text).unwrap();
        let call = |id: &str, tool_id: &str, arguments: &str| ToolCall {
            id: id.into(),
            tool_id: tool_id.into(),
            arguments: arguments.into(),
        };
        assert_eq!(
            tool_calls,
            [
                call("a", "queue", r#"{"actor":"mira","verb":"wait"}"#),
                call("call_1", "end_turn", "{}"),
                call("c", "perceive", "not json"),
            ]
        );
        assert_eq!(
            usage,
            Usage {
                prompt_tokens: Some(812),
                completion_tokens: Some(64),
                cached_tokens: Some(512),
                reasoning_tokens: Some(20),
            }
        );
    }
}
