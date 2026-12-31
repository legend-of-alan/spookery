//! The choices NPCs' habits leave open, as the host tells them to the GM and as a turn of the AI GM
//! shows them.

use std::path::{Path, PathBuf};

use cucumber::{given, then, when};
use serde_json::Value;
use spookery_engine::testing::{replace_habits, turn_off_habits};

use crate::support;
use crate::World;

use super::ai_gm_loop::{list_turn_observations, start_ai_gm_once};
use super::host;
use super::scripted_gm::find_ai_gm;

/// `nap` and `doze` keep their actor busy for 60 ticks and 2 ticks, and `brace` ends its modifier
/// one tick after the round it runs in.
const VERBS: &str = "
  - { id: nap, when: { verb: nap }, cost: { ticks: 60 }, do: [] }
  - { id: doze, when: { verb: doze }, cost: { ticks: 2 }, do: [] }
  - { id: brace, when: { verb: brace }, do: [modifier: { to: self, id: braced, add: 1, ticks: 1 }] }
";

const MODIFIERS: &str = "schema: modifiers
modifiers:
  - { id: braced, meter: vigor }
";

/// The rules of an NPC whose habits `tie`, `cannot run`, `have a best`, `restock` the shop
/// each round, or `take 2 ticks` to restock it.
fn build_rules_yaml(habits: &str) -> String {
    let build_habit = |id: &str, keys: &str| format!("  - {{ id: {id}, when: habit, {keys} }}\n");
    let never_runs_keys = "if: { players: { op: '<', value: 0 } }, do: []";
    match habits {
        "tie" => [
            build_habit("sweep", "do: []"),
            build_habit("polish", "do: []"),
        ]
        .concat(),
        "cannot run" => build_habit("sweep", never_runs_keys),
        "have a best" => {
            let best = build_habit("sweep", "factors: [{ weight: 1 }], do: []");
            best + &build_habit("polish", "do: []")
        }
        "restock" => build_habit(
            "restock",
            "do: [item: { of: 'area:docks_shop', tile: [2, 0], id: lamp_oil, add: 1 }]",
        ),
        "take 2 ticks" => build_habit(
            "restock",
            "cost: { ticks: 2 }, do: [item: { of: 'area:docks_shop', tile: [2, 0], id: lamp_oil, add: 1 }]",
        ),
        _ => panic!("no such habits: {habits}"),
    }
}

/// A docks copy with Mira in the shop, where the NPCs of `npc_ids` have the `habits`
/// `build_rules_yaml` names, and no other NPC has any.
fn copy_docks_pack(npc_ids: &[&str], habits: &str) -> PathBuf {
    let pack = support::copy_pack("docks", "npc-decisions");
    turn_off_habits(&pack);
    support::append(&pack.join("rules/verbs.yaml"), VERBS);
    std::fs::write(pack.join("rules/modifiers.yaml"), MODIFIERS).unwrap();
    for npc_id in npc_ids {
        replace_habits(&pack, npc_id, &build_rules_yaml(habits));
    }
    support::edit_save(&pack, |save| support::set_area(save, "mira", "docks_shop"));
    pack
}

async fn serve_with_gm_and_rowan(world: &mut World, pack: &Path) {
    host::serve_in_process(world, pack).await;
    host::claim_gm(world).await;
    host::claim_rowan(world, pack).await;
    world.pack = Some(pack.to_path_buf());
}

#[given(
    regex = r"^a docks session with a GM and a claimed PC beside Mira, whose habits (tie|cannot run|have a best)$"
)]
async fn a_gm_and_a_pc_beside_mira(world: &mut World, habits: String) {
    serve_with_gm_and_rowan(world, &copy_docks_pack(&["mira"], &habits)).await;
}

#[given(expr = "a docks session with a claimed PC beside Mira, whose habits cannot run")]
async fn a_pc_beside_mira(world: &mut World) {
    let pack = copy_docks_pack(&["mira"], "cannot run");
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(
    expr = "a docks session with a GM and a claimed PC beside Mira and Aldric, whose habits cannot run"
)]
async fn a_gm_and_a_pc_beside_mira_and_aldric(world: &mut World) {
    serve_with_gm_and_rowan(world, &copy_docks_pack(&["mira", "aldric"], "cannot run")).await;
}

/// Harbormouse's player, in the gate yard, stays, so the ticks stay live.
#[when(expr = "Rowan's player leaves and comes back {int} ticks later, with Harbormouse claimed")]
async fn rowans_player_leaves_and_comes_back(world: &mut World, ticks: usize) {
    let pack = host::find_pack(world).to_path_buf();
    host::claim_actor(world, &pack, "harbormouse").await;
    host::release_actor(world, "rowan").await;
    let players = &mut host::find_live_mut(world).players;
    players.retain(|player| player.actor_id != "rowan");
    for _ in 0..ticks {
        host::run_heartbeat(world).await;
    }
    host::claim_rowan(world, &pack).await;
}

/// `heard` lists each `round` message since `heartbeats pass with no verb queued` began: its round
/// index, then the actor and reason of each NPC decision, joined by `, `.
#[then(expr = "the GM heard of the rounds and NPC decisions {string}")]
async fn the_gm_heard_of(world: &mut World, heard: String) {
    host::send_gm_command(world, "status", "{}").await;
    let text = host::read_gm_text(world)[world.gm_text_offset..].to_string();
    let rounds = host::parse_messages(&text)
        .into_iter()
        .map(|message| message["payload"].clone())
        .filter(|payload| payload["kind"] == "round");
    let listed_rounds: Vec<String> = rounds
        .map(|round| {
            let round_index = round["round_index"].to_string();
            let decisions = list_actors_and_reasons(&round["report"]);
            [vec![round_index], decisions].concat().join(" ")
        })
        .collect();
    assert_eq!(listed_rounds.join(", "), heard, "{text}");
}

/// `actor reason` of each entry of `holder`'s `npc_decisions`.
fn list_actors_and_reasons(holder: &Value) -> Vec<String> {
    let decisions = holder["npc_decisions"].as_array().into_iter().flatten();
    decisions
        .map(|decision| format!("{} {}", decision["actor"], decision["reason"]).replace('"', ""))
        .collect()
}

#[given(
    regex = r"^a claimed PC beside Mira and Aldric, whose habits (cannot run|restock|take 2 ticks), and the AI GM connected$"
)]
async fn the_ai_gm_and_a_pc_beside_mira_and_aldric(world: &mut World, habits: String) {
    let pack = copy_docks_pack(&["mira", "aldric"], &habits);
    host::serve_in_process(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
    start_ai_gm_once(world).await;
}

/// `decisions` lists the `npc_decisions` of each turn as `actor reason`, joined by a space, and the
/// turns joined by `, `.
#[then(expr = "the model's turns showed the NPC decisions {string}")]
fn the_turns_showed(world: &mut World, decisions: String) {
    let observations = list_turn_observations(world);
    let turns: Vec<String> = (observations.iter())
        .map(|observation| list_actors_and_reasons(observation).join(" "))
        .collect();
    assert_eq!(turns.join(", "), decisions, "{observations:?}");
}

/// Waits until the model has read the turn.
#[when(expr = "a heartbeat runs with no verb queued and starts a turn")]
async fn a_heartbeat_starts_a_turn(world: &mut World) {
    host::run_heartbeat(world).await;
    let gm = find_ai_gm(world);
    gm.advance_until("a turn", async || {
        let observations = list_turn_observations(world);
        (!observations.is_empty()).then_some(()).ok_or("no turn")
    })
    .await;
}
