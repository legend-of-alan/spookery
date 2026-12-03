//! Steps for the rules check: journal lines that hold several rounds, and sessions that close or
//! are killed.

use cucumber::{given, when};

use super::common::replace_in_file;
use super::host;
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

#[when(expr = "a session plays {int} rounds and is killed")]
fn a_session_plays_rounds_and_is_killed(world: &mut World, count: usize) {
    let session = play_rounds(world, count);
    drop(session);
}

#[when(expr = "a session plays {int} rounds and closes")]
fn a_session_plays_rounds_and_closes(world: &mut World, count: usize) {
    let mut session = play_rounds(world, count);
    let failure =
        spookery_engine::startup::close(&mut session).unwrap_or_else(|err| panic!("close: {err}"));
    assert!(failure.is_none(), "{failure:?}");
}

/// A session on the pack that has played `count` empty rounds and is still open.
fn play_rounds(world: &World, count: usize) -> spookery_engine::Session {
    let mut session = spookery_engine::testing::resume(host::find_pack(world));
    for _ in 0..count {
        let last_round_at = session.world().last_round_at.clone();
        session
            .play(&spookery_engine::Presence::default(), &last_round_at)
            .unwrap_or_else(|err| panic!("round: {err}"));
    }
    session
}
