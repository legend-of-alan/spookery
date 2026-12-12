//! Verification: of the journal, which `spook verify` runs, and of the recorded rounds, which a
//! session runs past the last verified line and `spook verify` runs past the last pack change. Both
//! report what did not play the same way again as a `storage::journal::divergence::Divergence`.

pub mod journal;
pub mod rounds;
pub(crate) mod stretch;
pub mod trace;

/// What `spook verify` found: the `state_rev` the journal reaches, how many change lines it put in,
/// and the rounds it did not play again.
#[derive(Debug)]
pub struct Report {
    pub state_rev: u64,
    pub change_line_count: u64,
    /// The first and last round that ran under a pack the files no longer hash to, so verify
    /// did not play them again. Full verify fills it.
    pub unplayed_rounds: Option<(u64, u64)>,
    /// The first and last round past the last verification that no verification can play again,
    /// because the pack changed after them.
    pub unverified_rounds: Option<(u64, u64)>,
}
