//! The round crate has no cucumber harness. This is the scenario:
//!
//! ```gherkin
//! Feature: Verification matches the journal
//!
//!   Scenario: Random play passes verification
//!     Given the docks pack
//!     And a successful exert attempt adds one lamp oil
//!     When random legal player verbs and habit rounds are played
//!     Then the journal's rows reach the state hash of each line
//!     And playing each round again yields the effects and rows written in the journal
//! ```
//!
//! The docks attempt has an empty effect list, so the roll is not in the save.
//! The oil is what makes a verification that skipped the attempt roll change other rows.
//!
//! Deterministic in CI: 64 cases, seed `0x0018_0018`, no failure file.

use proptest::test_runner::{TestCaseError, TestRunner};

use super::support::{
    arb_rounds, assert_verification_passes, build_runner_config, play_rounds, TempPack,
};
use crate::testing::copy_pack;

#[test]
fn random_play_passes_verification() {
    let mut runner = TestRunner::new(build_runner_config());
    runner
        .run(&arb_rounds(), |rounds| {
            let pack = TempPack(copy_pack("docks", "prop-replay"));
            play_rounds(&pack.0, &rounds).map_err(TestCaseError::fail)?;
            assert_verification_passes(&pack.0)
        })
        .unwrap_or_else(|err| panic!("verification property failed: {err}"));
}
