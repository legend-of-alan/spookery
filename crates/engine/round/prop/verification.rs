//! The round crate has no cucumber harness. This is the scenario:
//!
//! ```gherkin
//! Feature: Verification matches the journal
//!
//!   Scenario Outline: Random play passes verification however many rounds a line holds
//!     Given the docks pack
//!     And a successful exert attempt adds one lamp oil
//!     And each journal line holds <commit_every> rounds and a checkpoint is taken every
//!       <checkpoint_every> rounds
//!     When random legal player verbs and habit rounds are played, and the session closes
//!     Then the journal's rows reach the state hash of each line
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

use proptest::test_runner::{Config, TestCaseError, TestRunner};

use super::support::{
    arb_rounds, build_runner_config, commit_rounds, set_line_rounds, verify_every_round, TempPack,
    CASES,
};
use crate::testing::copy_pack;

/// Each row's `commit_every` and `checkpoint_every`.
const LINE_ROUNDS: [(u64, u64); 4] = [(1, 1), (3, 4), (5, 100), (2, 3)];

#[test]
fn random_play_passes_verification_however_many_rounds_a_line_holds() {
    for (commit_every, checkpoint_every) in LINE_ROUNDS {
        let cases = CASES / LINE_ROUNDS.len() as u32;
        let mut runner = TestRunner::new(Config {
            cases,
            ..build_runner_config()
        });
        runner
            .run(&arb_rounds(), |rounds| {
                let pack = TempPack(copy_pack("docks", "prop-replay"));
                set_line_rounds(&pack.0, commit_every, checkpoint_every)
                    .map_err(TestCaseError::fail)?;
                commit_rounds(&pack.0, &rounds).map_err(TestCaseError::fail)?;
                verify_every_round(&pack.0, rounds.len()).map(drop)
            })
            .unwrap_or_else(|err| {
                panic!(
                    "verification property failed at commit_every {commit_every}, checkpoint_every {checkpoint_every}: {err}"
                )
            });
    }
}
