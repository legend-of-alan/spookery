//! Steps for verification: journal lines that hold several rounds, and sessions that close or
//! are killed.

use cucumber::{given, then, when};

use super::host;
use super::pack_copy::replace_in_file;
use crate::World;

#[given(expr = "each journal line holds {int} rounds")]
fn each_journal_line_holds_n_rounds(world: &mut World, rounds: u64) {
    crate::support::set_pack_rounds(host::find_pack(world), "commit_every", rounds);
}

#[when(expr = "Mira restocks lamp oil all day")]
fn mira_restocks_lamp_oil_all_day(world: &mut World) {
    let path = host::find_pack(world).join("cast/mira.md");
    let day = "          from: 480\n          to: 960\n";
    replace_in_file(&path, day, "          from: 0\n          to: 1439\n");
}

#[when(expr = "a session plays {int} round(s) and is killed")]
fn a_session_plays_rounds_and_is_killed(world: &mut World, count: usize) {
    let session = play_rounds(world, count);
    drop(session);
}

#[when(expr = "a session plays {int} rounds and closes")]
fn a_session_plays_rounds_and_closes(world: &mut World, round_count: usize) {
    let mut session = play_rounds(world, round_count);
    spookery_engine::startup::close(&mut session).unwrap_or_else(|err| panic!("close: {err}"));
}

/// A session on the pack that has played `count` empty rounds and is still open.
fn play_rounds(world: &World, count: usize) -> spookery_engine::Session {
    let mut session = spookery_engine::testing::resume(host::find_pack(world));
    for _ in 0..count {
        session
            .play(&spookery_engine::Presence::default())
            .unwrap_or_else(|err| panic!("round: {err}"));
    }
    session
}

#[when(expr = "the operator runs verify")]
async fn the_operator_runs_it(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["verify", pack.to_str().unwrap()]).await;
}

#[then(expr = "spook verify passes")]
async fn the_operator_sees_it_pass(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["verify", pack.to_str().unwrap()]).await;
    assert_eq!(
        world.exit_code,
        Some(0),
        "stdout:\n{}\nstderr:\n{}",
        world.stdout,
        world.stderr
    );
}

#[then(expr = "spook verify --quick passes")]
async fn spook_verify_quick_passes(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["verify", "--quick", pack.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}{}", world.stdout, world.stderr);
}
