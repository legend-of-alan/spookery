use cucumber::{given, then, when};
use spookery_engine::testing::{read_act, replay_world};

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use spookery_engine::testing::journal::list_round_keys;

use crate::support::{self, match_save_to_pack};
use crate::World;

use super::host::{self, wait};

/// The docks pack's `round_every_real_seconds`: one wake timer interval.
pub(crate) const INTERVAL: Duration = Duration::from_secs(300);

/// The docks save's world time.
const DOCKS_WORLD_TIME: u64 = 1080;

/// A docks copy served in this process, on a paused clock.
async fn serve_docks(world: &mut World, label: &str, idle: Option<&str>) -> PathBuf {
    let pack = support::copy_pack("docks", label);
    if let Some(value) = idle {
        write_idle(&pack, value);
    }
    world.pack = Some(pack.clone());
    host::serve_in_process(world, &pack).await;
    pack
}

/// Rowan's `wait` with a GM in the session: the id of the queued line.
async fn queue_rowan_wait(world: &mut World) -> String {
    let text = host::send_actor_line(world, "rowan", "wait", "\"kind\":\"queued\"").await;
    let line = text
        .lines()
        .find(|line| line.contains("\"kind\":\"queued\""))
        .unwrap_or_else(|| panic!("no queued line\n{text}"));
    let queued: Value = serde_json::from_str(line).unwrap_or_else(|err| panic!("{err}\n{line}"));
    queued["payload"]["intent"].as_str().unwrap().to_string()
}

/// Rowan's `wait` with no GM commits its own round.
pub(crate) async fn commit_rowan_wait(world: &mut World, pack: &Path) {
    let before = list_round_keys(pack).len();
    host::write_actor_line(world, "rowan", "wait");
    host::wait_committed_wait(pack, "rowan", before).await;
}

/// Advance one interval, then read status so the wake it sent has run.
pub(crate) async fn advance_and_read_status(world: &mut World, by: Duration) {
    host::advance(world, by).await;
    let _ = host::read_presence(world).await;
}

fn write_idle(pack: &Path, value: &str) {
    support::add_time_key(pack, "idle", value);
    match_save_to_pack(pack);
}

/// With a GM in the session, Rowan queues a wait. Wakes come while Rowan drops and claims again.
#[when(expr = "a queued wait meets wakes while the player drops and claims again")]
async fn a_queued_wait_meets_wakes(world: &mut World) {
    let pack = serve_docks(world, "wakes", None).await;
    host::claim_rowan(world, &pack).await;
    advance_and_read_status(world, INTERVAL).await;
    host::release_probe_gm(world).await;
    host::claim_gm(world).await;
    let id = queue_rowan_wait(world).await;
    advance_and_read_status(world, INTERVAL).await;
    host::release_actor(world, "rowan").await;
    host::wait_players(world, 0).await;
    advance_and_read_status(world, INTERVAL).await;
    host::find_live_mut(world).players.clear();
    host::claim_rowan(world, &pack).await;
    let status = host::send_gm_tool_call(world, 4, "status", "{}").await;
    let reply = host::read_reply(&status);
    let rows = reply["queued"]
        .as_array()
        .unwrap_or_else(|| panic!("no queue\n{status}"));
    assert_eq!(rows.len(), 1, "{status}");
    assert_eq!(rows[0]["id"], id.as_str(), "{status}");
    assert_eq!(rows[0]["actor"], "rowan", "{status}");
    assert_eq!(replay_world(&pack).world_time, DOCKS_WORLD_TIME);
}

#[when(expr = "a committed wait wakes early")]
async fn a_committed_wait_wakes_early(world: &mut World) {
    let pack = serve_docks(world, "early-wake", None).await;
    host::claim_rowan(world, &pack).await;
    commit_rowan_wait(world, &pack).await;
    let committed = replay_world(&pack);
    assert_eq!(committed.world_time, 1085);
    host::release_actor(world, "rowan").await;
    host::wait_players(world, 0).await;
    host::release_probe_gm(world).await;
    advance_and_read_status(world, INTERVAL).await;
    let now = replay_world(&pack);
    assert_eq!(now.world_time, committed.world_time);
    assert_eq!(now.round_index, committed.round_index);
}

#[when(expr = "a queued wait is due")]
async fn a_queued_wait_is_due(world: &mut World) {
    let pack = serve_docks(world, "due-wake", None).await;
    assert_eq!(replay_world(&pack).last_round_at, "2026-01-01T00:00:00Z");
    host::claim_gm(world).await;
    host::claim_rowan(world, &pack).await;
    let _ = queue_rowan_wait(world).await;
    host::release_actor(world, "rowan").await;
    host::wait_players(world, 0).await;
    let _ = host::release_gm(world).await;
    advance_and_read_status(world, INTERVAL).await;
    let now = replay_world(&pack);
    assert_eq!(now.round_index, 12);
    assert_eq!(now.world_time, 1800);
    assert_eq!(read_act(&now, "rowan").last_act_round, 1);
    host::release_probe_gm(world).await;
    advance_and_read_status(world, INTERVAL).await;
    assert_eq!(replay_world(&pack).round_index, 12);
}

/// With idle off no timer is armed, so an empty host writes nothing however
/// long it stays idle. The docks save's stamp is already past due.
#[when(expr = "idle is off and an empty session wakes after {int} seconds")]
async fn idle_is_off_and_an_empty_session_wakes(world: &mut World, seconds: u64) {
    let pack = serve_docks(world, "idle-off-empty", Some("off")).await;
    advance_and_read_status(world, Duration::from_secs(seconds)).await;
    let opened = host::find_live_mut(world).opened_save.clone();
    let now = fs::read(pack.join("state/save.yaml")).unwrap();
    assert_eq!(now, opened, "the save changed");
}

#[when(expr = "idle is off and a player waits and spook round runs")]
async fn idle_is_off_and_a_player_waits(world: &mut World) {
    let pack = serve_docks(world, "idle-off-play", Some("off")).await;
    host::claim_rowan(world, &pack).await;
    commit_rowan_wait(world, &pack).await;
    host::stop(world);
    let now = replay_world(&pack);
    assert_eq!(now.world_time, 1085);
    assert_eq!(now.round_index, 1);
    host::run(world, &["round", pack.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    let now = replay_world(&pack);
    assert_eq!(now.round_index, 2);
    assert_eq!(now.world_time, 1145);
}

#[when(expr = "idle is off and the GM commits a queued wait")]
async fn idle_is_off_and_the_gm_commits(world: &mut World) {
    let pack = serve_docks(world, "idle-off-commit", Some("off")).await;
    host::claim_gm(world).await;
    host::claim_rowan(world, &pack).await;
    let _ = queue_rowan_wait(world).await;
    assert_eq!(replay_world(&pack).round_index, 0);
    let done = host::send_gm_tool_call(world, 5, "commit", r#"{"include_round":true}"#).await;
    assert_eq!(host::read_reply(&done)["kind"], "committed", "{done}");
    let now = replay_world(&pack);
    assert_eq!(now.world_time, 1085);
    assert_eq!(now.round_index, 1);
}

/// A docks session with no claims that commits a checkpoint every round, served in this process,
/// wakes one interval later and plays its idle rounds.
#[when(expr = "a session with no claims and a checkpoint every round wakes past its interval")]
async fn a_session_with_no_claims_and_a_checkpoint_every_round_wakes(world: &mut World) {
    let pack = support::copy_pack("docks", "idle-checkpoint");
    support::set_pack_rounds(&pack, "checkpoint_every", 1);
    world.pack = Some(pack.clone());
    host::serve_in_process(world, &pack).await;
    advance_and_read_status(world, INTERVAL).await;
    wait::until("the save to reach round 12", async || {
        let round_index = replay_world(&pack).round_index;
        if round_index == 12 {
            Ok(())
        } else {
            Err(round_index)
        }
    })
    .await;
}

/// `verified_ref.json` comes to name the save's round and `state_rev` while the host still runs.
#[then(expr = "the host verifies up to the last idle round")]
async fn the_host_verifies_up_to_the_last_idle_round(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let now = replay_world(&pack);
    let want = (now.round_index, now.state_rev);
    let verified_ref_file = pack.join("state/journal/verified_ref.json");
    wait::until("a verified ref at the last idle round", async || {
        let Ok(text) = fs::read_to_string(&verified_ref_file) else {
            return Err("no verified ref".to_string());
        };
        let verified: Value =
            serde_json::from_str(&text).unwrap_or_else(|err| panic!("{err}\n{text}"));
        let got = (
            verified["round_index"].as_u64(),
            verified["state_rev"].as_u64(),
        );
        if got == (Some(want.0), Some(want.1)) {
            Ok(())
        } else {
            Err(text)
        }
    })
    .await;
}

/// A docks copy whose `world/world.yaml` sets the idle pace and ticks, served in this process.
#[given(
    expr = "world\\/world.yaml sets an idle round every {int} real seconds, each writing {int} ticks"
)]
async fn world_yaml_sets_an_idle_round(world: &mut World, seconds: u64, ticks: u64) {
    let pack = support::copy_pack("docks", "idle-pace");
    support::add_time_key(&pack, "round_every_real_seconds", &seconds.to_string());
    support::add_time_key(&pack, "idle_ticks_per_round", &ticks.to_string());
    match_save_to_pack(&pack);
    world.pack = Some(pack.clone());
    host::serve_in_process(world, &pack).await;
}

#[when(expr = "the host runs with no player present for {int} real seconds")]
async fn the_host_runs_with_no_player_present(world: &mut World, seconds: u64) {
    advance_and_read_status(world, Duration::from_secs(seconds)).await;
}

#[then(expr = "{int} idle rounds have played and written {int} ticks each")]
async fn idle_rounds_have_played(world: &mut World, rounds: u64, ticks: u64) {
    let pack = host::find_pack(world);
    let want = (rounds, DOCKS_WORLD_TIME + rounds * ticks);
    wait::until("the idle rounds to play", async || {
        let now = replay_world(pack);
        let got = (now.round_index, now.world_time);
        if got == want {
            Ok(())
        } else {
            Err(format!("{got:?}"))
        }
    })
    .await;
}
