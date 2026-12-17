use std::sync::{Arc, Mutex};

use crate::mcp_client::{build_event_line, GmClient};
use serde_json::Value;

use super::{find_live, find_live_mut, push_line, read_mcp_addr, wait};
use crate::support;
use crate::World;

pub(crate) async fn claim_gm(world: &mut World) {
    let mcp_addr = read_mcp_addr(world).parse().unwrap();
    let gm = GmClient::connect(mcp_addr)
        .await
        .unwrap_or_else(|err| panic!("claim GM: {err}"));
    find_live_mut(world).gm = Some(gm);
}

pub(crate) async fn send_gm_tool_call(
    world: &mut World,
    id: u64,
    tool_id: &str,
    arguments: &str,
) -> String {
    let live = find_live_mut(world);
    let gm = live.gm.as_mut().unwrap_or_else(|| panic!("no GM claim"));
    send_tool_call(gm, &live.gm_text, id, tool_id, arguments).await
}

/// A tool call from the GM that called `release` and kept its session.
pub(crate) async fn send_closed_gm_tool_call(
    world: &mut World,
    tool_id: &str,
    arguments: &str,
) -> String {
    let live = find_live_mut(world);
    let gm = live
        .closed_gm
        .as_mut()
        .unwrap_or_else(|| panic!("no closed GM"));
    send_tool_call(gm, &live.gm_text, 92, tool_id, arguments).await
}

/// One tool call. Its events and its result land in the GM text.
async fn send_tool_call(
    gm: &mut GmClient,
    gm_text: &Arc<Mutex<String>>,
    id: u64,
    tool_id: &str,
    arguments: &str,
) -> String {
    let value: Value =
        serde_json::from_str(arguments).unwrap_or_else(|err| panic!("arguments: {err}"));
    let tool_result = gm
        .call(tool_id, &value)
        .await
        .unwrap_or_else(|err| panic!("gm call: {err}"));
    for event in gm.drain_events() {
        push_line(gm_text, &build_event_line(&event));
    }
    let raw = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "structuredContent": tool_result }
    })
    .to_string();
    push_line(gm_text, &raw);
    raw
}

/// Waits until the GM text contains `pattern`, and returns that text.
pub(crate) async fn wait_gm(world: &mut World, pattern: &str) -> String {
    wait::until(pattern, async || {
        let text = drain_gm_text(world);
        if text.contains(pattern) {
            Ok(text)
        } else {
            Err(text)
        }
    })
    .await
}

pub(crate) fn drain_gm_text(world: &mut World) -> String {
    let live = find_live_mut(world);
    if let Some(gm) = live.gm.as_mut() {
        for received in gm.drain() {
            let line = match received {
                Ok(event) => build_event_line(&event),
                Err(err) => err.to_string(),
            };
            push_line(&live.gm_text, &line);
        }
    }
    support::read_text(&live.gm_text)
}

/// Ends the GM's MCP session, and adds the events its stream carried after the last drain to
/// the GM text.
pub(crate) async fn close_gm(world: &mut World) {
    let live = find_live_mut(world);
    let gm = live.gm.take().unwrap_or_else(|| panic!("no GM on /mcp"));
    for received in gm.close_and_drain().await {
        let line = match received {
            Ok(event) => build_event_line(&event),
            Err(line) => line,
        };
        push_line(&live.gm_text, &line);
    }
}

/// Sends `release` and returns its reply once the GM claim is free.
pub(crate) async fn release_gm(world: &mut World) -> String {
    send_gm_release(world, false).await
}

/// `release`, keeping the MCP session so a later call can be refused.
pub(crate) async fn release_gm_keep_session(world: &mut World) -> String {
    send_gm_release(world, true).await
}

async fn send_gm_release(world: &mut World, keep_session: bool) -> String {
    let text = send_gm_tool_call(world, 91, "release", "{}").await;
    assert!(
        text.contains("{\"kind\":\"released\"}"),
        "the host did not confirm the GM claim was released\n{text}"
    );
    let live = find_live_mut(world);
    let gm = live.gm.take();
    if keep_session {
        live.closed_gm = gm;
    }
    live.gm_probe = false;
    text
}

pub(crate) async fn release_probe_gm(world: &mut World) {
    if find_live(world).gm_probe {
        let _ = release_gm(world).await;
    }
}

pub(crate) async fn read_presence(world: &mut World) -> (u32, Vec<String>) {
    let payload = call_status(world).await;
    let player_count = payload["presence"]["players"]
        .as_u64()
        .unwrap_or_else(|| panic!("players\n{payload}")) as u32;
    let actor_ids = payload["presence"]["actors_present"]
        .as_array()
        .unwrap_or_else(|| panic!("actors\n{payload}"))
        .iter()
        .map(|id| {
            id.as_str()
                .unwrap_or_else(|| panic!("actor\n{payload}"))
                .to_string()
        })
        .collect();
    (player_count, actor_ids)
}

pub(crate) async fn call_status(world: &mut World) -> Value {
    if find_live(world).gm.is_none() {
        let mcp_addr = read_mcp_addr(world).parse().unwrap();
        let gm = GmClient::connect(mcp_addr)
            .await
            .unwrap_or_else(|err| panic!("status: {err}"));
        let live = find_live_mut(world);
        live.gm = Some(gm);
        live.gm_probe = true;
    }
    call_gm_tool(world, "status", "{}").await
}

/// One GM tool call; the payload of its reply.
pub(crate) async fn call_gm_tool(world: &mut World, tool_id: &str, arguments: &str) -> Value {
    read_reply(&send_gm_tool_call(world, 1, tool_id, arguments).await)
}

/// The payload of the reply in a tool call's result line: the last message.
pub(crate) fn read_reply(line: &str) -> Value {
    let messages = read_messages(line);
    messages
        .last()
        .map(|reply| reply["payload"].clone())
        .unwrap_or_else(|| panic!("no reply\n{line}"))
}

/// Every message a tool result holds, the reply last.
pub(crate) fn read_messages(line: &str) -> Vec<Value> {
    let value: Value =
        serde_json::from_str(line).unwrap_or_else(|err| panic!("result json: {err}\n{line}"));
    let messages = value["result"]["structuredContent"]["messages"].as_array();
    messages.cloned().unwrap_or_default()
}

/// Every message the GM's tool results in `gm_text` hold, in order.
pub(crate) fn read_result_messages(gm_text: &str) -> Vec<Value> {
    gm_text
        .lines()
        .filter(|line| line.contains("\"structuredContent\""))
        .flat_map(read_messages)
        .collect()
}

pub(crate) async fn wait_players(world: &mut World, expected: u32) {
    wait_presence(world, &format!("players {expected}"), |player_count, _| {
        player_count == expected
    })
    .await;
}

/// Waits until the GM status presence passes `done`; `label` names it in the panic.
pub(crate) async fn wait_presence(
    world: &mut World,
    label: &str,
    done: impl Fn(u32, &[String]) -> bool,
) {
    wait::until(label, async || {
        let (player_count, actor_ids) = read_presence(world).await;
        if done(player_count, &actor_ids) {
            Ok(())
        } else {
            Err(format!("{player_count} players, actors {actor_ids:?}"))
        }
    })
    .await;
}
