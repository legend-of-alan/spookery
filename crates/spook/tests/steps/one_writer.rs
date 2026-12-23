use cucumber::{given, then, when};

use crate::support::{self, copy_pack};
use crate::World;

use super::host;

#[given(expr = "spook run is serving a docks session")]
async fn spook_run_is_serving_a_docks_session(world: &mut World) {
    let pack = copy_pack("docks", "one-writer");
    host::listen(world, &pack).await;
    world.pack = Some(pack);
}

#[when(expr = "the host runs spook {word} on that pack")]
async fn the_host_runs_spook_on_that_pack(world: &mut World, command: String) {
    world.state_files = host::read_state_files(host::find_pack(world));
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &[&command, pack.to_str().unwrap()]).await;
}

#[given(expr = "spook round was refused")]
async fn spook_round_was_refused(world: &mut World) {
    the_host_runs_spook_on_that_pack(world, "round".to_string()).await;
    spook_exits_non_zero_with(world, "round".to_string(), "COMMIT_CONFLICT".to_string());
}

#[then(expr = "spook {word} exits non-zero with {word}")]
fn spook_exits_non_zero_with(world: &mut World, command: String, code: String) {
    assert_ne!(world.exit_code, Some(0), "spook {command} exited 0");
    assert!(world.stderr.contains(&code), "{}", world.stderr);
}

#[then(expr = "the state is unchanged")]
fn the_state_is_unchanged(world: &mut World) {
    assert_eq!(
        host::read_state_files(host::find_pack(world)),
        world.state_files,
        "state/ changed"
    );
}

#[when(expr = "a claimed PC plays a verb")]
async fn a_claimed_pc_plays_a_verb(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::claim_rowan(world, &pack).await;
    host::send_actor_line(world, "rowan", "wait", "\"kind\":").await;
    host::wait_committed_wait(&pack, "rowan", 0).await;
}

#[when(expr = "spook run stops")]
fn spook_run_stops(world: &mut World) {
    host::find_live_mut(world).process.take();
}

#[when(expr = "spook run is stopped while the GM is in the session")]
fn spook_run_is_stopped_while_the_gm_is_in_the_session(world: &mut World) {
    assert!(host::find_live_mut(world).gm.is_some(), "no GM claim");
    let (status, stderr) = host::interrupt(world).expect("no spook run child");
    world.exit_code = status.code();
    world.stderr = stderr;
}

#[then(expr = "spook run exits 0")]
fn spook_run_exits_0(world: &mut World) {
    assert_eq!(
        world.exit_code,
        Some(0),
        "spook run exited\n{}",
        world.stderr
    );
}

#[then(expr = "the pack can be opened again")]
fn the_pack_can_be_opened_again(world: &mut World) {
    drop(support::resume(host::find_pack(world)));
}

#[when(expr = "the host runs spook {word} on a missing pack")]
async fn the_host_runs_spook_on_a_missing_pack(world: &mut World, command: String) {
    let pack = copy_pack("docks", "missing-pack");
    let missing = pack.join("no-such-pack");
    world.pack = Some(pack);
    host::run(world, &[&command, missing.to_str().unwrap()]).await;
}
