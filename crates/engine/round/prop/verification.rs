//! The round crate has no cucumber harness. This is the scenario:
//!
//! ```gherkin
//! Feature: Verification matches the journal
//!
//!   Scenario Outline: Random play passes verification however many rounds a line holds
//!     Given the docks pack
//!     And Bram has three scored habits, two of which tie at the top while a player is present
//!     And a successful exert attempt adds one lamp oil
//!     And each journal line holds <commit_every> rounds and a checkpoint is taken every
//!       <checkpoint_every> rounds
//!     When random legal player verbs and habit rounds are played, with random heartbeats after
//!       each, some of them empty ticks the journal leaves out, and the session closes
//!     Then the journal's rows reach the state hash of each line, and the save as it stood after the
//!       last round the journal holds, byte for byte, its round_index and world time among it
//!     And verification plays every round again, each with what the journal says it showed,
//!       and each line's rounds change its rows
//!
//!     Examples:
//!       | commit_every | checkpoint_every |
//!       | 1            | 1                |
//!       | 3            | 4                |
//!       | 5            | 100              |
//!       | 2            | 3                |
//! ```
//!
//! The docks attempt has an empty effect list, so the roll is not in the save.
//! The oil is what makes a verification that skipped the attempt roll change other rows.
//!
//! Deterministic in CI: 16 cases for each row, 64 in all, seed `0x0018_0018`, no failure file.

use std::cell::Cell;

use proptest::prelude::*;
use proptest::test_runner::{Config, TestCaseError, TestRunner};

use super::support::{
    arb_rounds, build_runner_config, commit_rounds, set_line_rounds, verify_every_round, TempPack,
    CASES,
};
use crate::testing::{copy_pack, replace_habits, replay_pack, turn_off_habits};

/// Each row's `commit_every` and `checkpoint_every`.
const LINE_ROUNDS: [(u64, u64); 4] = [(1, 1), (3, 4), (5, 100), (2, 3)];

/// Each habit leaves Bram another vigor, so a verification that scored them or broke the tie
/// another way would change other rows.
const BRAM_HABITS: &str = "  - id: rest
    when: habit
    factors: [{ weight: 1 }]
    do: [meter: { of: self, id: vigor, set: 1 }]
  - id: pace
    when: habit
    factors: [{ weight: 2, if: { players: { op: '>=', value: 1 } } }]
    do: [meter: { of: self, id: vigor, set: 2 }]
  - id: hum
    when: habit
    factors: [{ weight: 2, if: { players: { op: '>=', value: 1 } } }]
    do: [meter: { of: self, id: vigor, set: 3 }]
";

#[test]
fn random_play_passes_verification_however_many_rounds_a_line_holds() {
    let empty_tick_count = Cell::new(0);
    for (commit_every, checkpoint_every) in LINE_ROUNDS {
        let cases = CASES / LINE_ROUNDS.len() as u32;
        let mut runner = TestRunner::new(Config {
            cases,
            ..build_runner_config()
        });
        runner
            .run(&(arb_rounds(), any::<bool>()), |(rounds, has_habits)| {
                let pack = TempPack(copy_pack("docks", "prop-replay"));
                set_line_rounds(&pack.0, commit_every, checkpoint_every)
                    .map_err(TestCaseError::fail)?;
                replace_habits(&pack.0, "bram", BRAM_HABITS);
                if !has_habits {
                    turn_off_habits(&pack.0);
                }
                let played = commit_rounds(&pack.0, &rounds).map_err(TestCaseError::fail)?;
                empty_tick_count.set(empty_tick_count.get() + played.empty_tick_count);
                let replayed = replay_pack(&pack.0).map_err(|err| TestCaseError::fail(err.to_string()))?;
                let replayed_text = String::from_utf8_lossy(&replayed.replayed_yaml);
                prop_assert_eq!(replayed_text, played.save_text);
                verify_every_round(&pack.0, played.round_count).map(drop)
            })
            .unwrap_or_else(|err| {
                panic!(
                    "verification property failed at commit_every {commit_every}, checkpoint_every {checkpoint_every}: {err}"
                )
            });
    }
    assert!(empty_tick_count.get() > 0, "no heartbeat was an empty tick");
}
