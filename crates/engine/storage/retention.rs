//! Trim the journal to the rounds a host keeps: remove whole closed bundles, oldest first, make
//! the checkpoint that ended the last one removed the base, and remove the checkpoint files older
//! than it and the pack versions neither the base nor a line past it names.

use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use crate::diagnostic;
use crate::hash::compute_blake2s_tagged;
use crate::storage::bundle;
use crate::storage::durability::{self, fsync_dir, write_atomic};
use crate::storage::journal::line;
use crate::storage::lock_guard::WriteGuard;
use crate::storage::pack_versions;
use crate::storage::save;
use crate::Reason;

/// Remove the closed bundles of the pack at `root` that the base already holds, then the oldest
/// closed bundle while the ones left after it still hold at least `trim_after` rounds. The newest
/// closed bundle always stays. The checkpoint that ended the last removed bundle becomes
/// `journal/base.yaml` before any file is removed, and the checkpoint files older than the base and
/// the pack versions neither the base nor a line past it names go last, so a trim that stops partway
/// leaves a pack that opens and verifies, and the next trim finishes it. A pack with no
/// `journal/base.yaml`, closed bundles that do not follow on from the base, or a checkpoint file
/// that does not hash to its checkpoint line stops the trim before the base changes.
pub(crate) fn trim(
    root: &Path,
    trim_after: NonZeroU64,
    write_guard: &WriteGuard,
) -> Result<(), Reason> {
    let base_bytes = save::file::read_bytes(&root.join(bundle::BASE_FILE))?;
    let base_rev = (save::parse_bytes(&base_bytes))
        .map_err(|diagnostics| diagnostic::find_reason(&diagnostics))?
        .state_rev;
    let closed_bundles = read_closed_bundles(root)?;
    let closed_lines = closed_bundles.iter().flat_map(|(_, lines)| lines);
    if let Err(error) = line::check_sequence(closed_lines, base_rev, None, &base_bytes) {
        tracing::debug!(%error, "the closed bundles do not follow on from the base");
        return Err(Reason::JournalDiverged);
    }
    let to_remove = &closed_bundles[..count_to_remove(&closed_bundles, base_rev, trim_after)];
    let checkpoint = (to_remove.last())
        .and_then(|(_, lines)| line::find_latest_checkpoint(lines))
        .filter(|checkpoint| checkpoint.state_rev > base_rev);
    if let Some(checkpoint) = checkpoint {
        promote_to_base(root, checkpoint)?;
    }
    for (bundle_path, _) in to_remove {
        durability::remove_file(bundle_path)?;
        fsync_dir(&root.join(bundle::JOURNAL_DIR))?;
    }
    remove_checkpoints_before(
        root,
        checkpoint.map_or(base_rev, |checkpoint| checkpoint.state_rev),
    )?;
    pack_versions::remove_unused(root, write_guard);
    Ok(())
}

/// The closed bundles, oldest first, each with its path and its lines.
fn read_closed_bundles(root: &Path) -> Result<Vec<(PathBuf, Vec<line::Line>)>, Reason> {
    let bundles = bundle::read_lines_by_file(root).map_err(|error| error.reason)?;
    let closed_bundles = (bundles.into_iter())
        .filter(|(bundle_file, _)| bundle_file.ends_with(bundle::CLOSED))
        .map(|(bundle_file, lines)| (root.join(bundle::JOURNAL_DIR).join(bundle_file), lines));
    Ok(closed_bundles.collect())
}

/// How many of the oldest `closed_bundles` a trim removes: every one but the newest that ends at
/// or before `base_rev`, then the oldest while the rest hold at least `trim_after` rounds.
fn count_to_remove(
    closed_bundles: &[(PathBuf, Vec<line::Line>)],
    base_rev: u64,
    trim_after: NonZeroU64,
) -> usize {
    let is_held_by_base = |(_, lines): &&(PathBuf, Vec<line::Line>)| {
        (lines.last()).is_some_and(|last| last.state_rev_after() <= base_rev)
    };
    let older_bundles = &closed_bundles[..closed_bundles.len().saturating_sub(1)];
    let mut remove_count = older_bundles.iter().take_while(is_held_by_base).count();
    let mut kept_round_count: u64 = (closed_bundles[remove_count..].iter())
        .map(|(_, lines)| count_rounds(lines))
        .sum();
    while let Some((_, oldest_lines)) = closed_bundles.get(remove_count) {
        let oldest_round_count = count_rounds(oldest_lines);
        if kept_round_count - oldest_round_count < trim_after.get() {
            break;
        }
        kept_round_count -= oldest_round_count;
        remove_count += 1;
    }
    remove_count
}

fn count_rounds(lines: &[line::Line]) -> u64 {
    let count_line_rounds = |line: &line::Line| match line {
        line::Line::Change(change) => change.rounds.len() as u64,
        line::Line::Checkpoint(_) => 0,
    };
    lines.iter().map(count_line_rounds).sum()
}

/// Write the checkpoint file of `checkpoint` as `journal/base.yaml`, once its bytes hash to the
/// checkpoint's `state_hash`.
fn promote_to_base(root: &Path, checkpoint: &line::Checkpoint) -> Result<(), Reason> {
    let checkpoint_path = bundle::build_checkpoint_path(root, checkpoint.state_rev);
    let checkpoint_bytes = save::file::read_bytes(&checkpoint_path)?;
    if compute_blake2s_tagged(&checkpoint_bytes) != checkpoint.state_hash {
        tracing::debug!(
            state_rev = checkpoint.state_rev,
            "the checkpoint file does not hash to its checkpoint line"
        );
        return Err(Reason::JournalDiverged);
    }
    write_atomic(&root.join(bundle::BASE_FILE), &checkpoint_bytes)
}

/// Remove every checkpoint file whose `state_rev` is below `base_rev`.
fn remove_checkpoints_before(root: &Path, base_rev: u64) -> Result<(), Reason> {
    let old_checkpoint_paths: Vec<PathBuf> = (bundle::list_checkpoints(root)?.into_iter())
        .filter(|(state_rev, _)| *state_rev < base_rev)
        .map(|(_, checkpoint_path)| checkpoint_path)
        .collect();
    for checkpoint_path in &old_checkpoint_paths {
        durability::remove_file(checkpoint_path)?;
    }
    if old_checkpoint_paths.is_empty() {
        return Ok(());
    }
    fsync_dir(&root.join(bundle::CHECKPOINTS_DIR))
}
