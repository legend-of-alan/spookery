//! Build a new pack from a live one: the live pack's files, and the save its world had after an
//! earlier round, rebuilt from the journal by its rows. The live pack is only read, and its
//! journal is read under the read lock.

use std::path::Path;

use crate::loader;
use crate::session::commit;
use crate::storage::bundle;
use crate::storage::journal::divergence;
use crate::storage::journal::line;
use crate::storage::lock;
use crate::storage::save;
use crate::verification::stretch;

/// The files of a new pack, each as its path from the pack root joined by `/` and its bytes,
/// and the round its save stands after.
pub struct Fork {
    pub files: Vec<(String, Vec<u8>)>,
    pub round_index: u64,
}

/// The pack at `pack` with its world as it stood after round `round_index`, or after the last
/// line that ends at or before it when the round falls inside a line. The pack files are copied
/// as bytes and never parsed. The save keeps its `world_id`, seed, `state_rev` and `pack_rev`,
/// and its `last_round_at` is `now_unix_secs`. `None` when the journal does not hold the round:
/// it holds the rounds from the base's to the last one past the base.
pub fn build(
    pack: &Path,
    round_index: u64,
    now_unix_secs: u64,
) -> Result<Option<Fork>, divergence::Error> {
    let read_guard = lock::take_read(pack)?;
    let lines = bundle::read_lines(pack)?;
    let base_bytes = bundle::read_base(pack)?;
    drop(read_guard);
    let base_save = save::parse_bytes(&base_bytes)?;
    let is_past_base = |change: &line::Change| change.state_rev_after > base_save.state_rev;
    let tip_round_index = stretch::find_round_span(&lines, is_past_base)
        .map_or(base_save.round_index, |(_, last_round_index)| {
            last_round_index
        });
    if !(base_save.round_index..=tip_round_index).contains(&round_index) {
        return Ok(None);
    }
    let state_rev = line::find_state_rev_after_round(&lines, round_index, base_save.state_rev);
    let report = line::apply_journal(&lines, &base_bytes, Some(state_rev))?;
    let mut rebuilt_save = save::parse_bytes(&report.replayed_yaml)?;
    rebuilt_save.last_round_at = commit::format_utc(now_unix_secs)?;
    let mut files = loader::pack_files::read_all(pack)?;
    files.push((
        save::FILE.to_string(),
        save::emit(&rebuilt_save)?.into_bytes(),
    ));
    Ok(Some(Fork {
        files,
        round_index: rebuilt_save.round_index,
    }))
}
