//! The stretch of the journal verification plays again, and the rounds no verification can play
//! again.

use std::path::Path;
use std::sync::Arc;

use super::{apply_line, Error};
use crate::game::Save;
use crate::loader;
use crate::session;
use crate::store::bundle;
use crate::store::journal;
use crate::store::journal::line;
use crate::store::save;
use crate::verifier;

/// The lines verification plays again, oldest first, and the save they start from.
pub(crate) struct Stretch {
    pub(crate) lines: Vec<line::Line>,
    pub(crate) save: Save,
}

/// The verification of `session`'s committed lines past the last verified one, or past the last
/// line that moved `pack_rev`, whichever is later. `None` when no line is past both, or when the
/// pack files no longer hash to the tip's `pack_rev`.
pub(crate) fn build_verification<Lock>(
    session: &session::Session<Lock>,
) -> Result<Option<verifier::Verification>, Error> {
    let root = session.root();
    let pack_rev = &session.world().pack_rev;
    if loader::hash(root)? != *pack_rev {
        return Ok(None);
    }
    let verified_ref = bundle::refs::read_verified(root)?;
    let state_rev = session.world().state_rev;
    if (verified_ref.as_ref()).is_some_and(|verified_ref| verified_ref.state_rev == state_rev) {
        return Ok(None);
    }
    let Some(stretch) = find(root, verified_ref.as_ref(), None)? else {
        return Ok(None);
    };
    let Some(line::Line::Change(tip)) = stretch.lines.last() else {
        return Ok(None);
    };
    let last_round = stretch.lines.iter().rev().find_map(|line| match line {
        line::Line::Change(change) => change.rounds.last(),
        line::Line::Checkpoint(_) => None,
    });
    let reached_ref = journal::refs::Verified {
        round_index: last_round.map_or(stretch.save.round_index, |round| round.round_index),
        state_rev: tip.state_rev_after,
        pack_rev: pack_rev.clone(),
        chain: tip.chain.clone(),
    };
    Ok(Some(verifier::Verification {
        lines: stretch.lines,
        save: stretch.save,
        defs: Arc::clone(session.defs()),
        reached_ref,
    }))
}

/// Whether a stretch starts after `change`: it moved `pack_rev`, or it is the line
/// `verified_ref` names.
fn is_boundary(change: &line::Change, verified_ref: Option<&journal::refs::Verified>) -> bool {
    change.get_pack_rev().is_some()
        || verified_ref.is_some_and(|verified_ref| {
            verified_ref.state_rev == change.state_rev_after && verified_ref.chain == change.chain
        })
}

/// The lines past the last one `is_boundary` names, and the save they start from, rebuilt by
/// rows from the checkpoint before them, or, when there is none, from `base`, or the pack's base
/// when `base` is `None`. `None` when no line is past it. It reads the journal backward and stops
/// at that checkpoint.
pub(crate) fn find(
    root: &Path,
    verified_ref: Option<&journal::refs::Verified>,
    base: Option<&[u8]>,
) -> Result<Option<Stretch>, Error> {
    let mut lines: Vec<line::Line> = Vec::new();
    let mut lines_before: Vec<line::Line> = Vec::new();
    let mut start_bytes: Option<Vec<u8>> = None;
    let mut is_past_start = true;
    let mut next_checkpoint_rev = None;
    'bundles: for (bundle_file, bundle_path) in bundle::list(root)?.into_iter().rev() {
        for line in bundle::read_one(&bundle_file, &bundle_path)?
            .into_iter()
            .rev()
        {
            let change = match &line {
                line::Line::Change(change) => change,
                line::Line::Checkpoint(checkpoint) if is_past_start => {
                    next_checkpoint_rev = Some(checkpoint.state_rev);
                    continue;
                }
                line::Line::Checkpoint(checkpoint) => {
                    let checkpoint_path = bundle::build_checkpoint_path(root, checkpoint.state_rev);
                    start_bytes = Some(save::file::read_bytes(&checkpoint_path)?);
                    break 'bundles;
                }
            };
            if is_past_start && is_boundary(change, verified_ref) {
                if lines.is_empty() {
                    return Ok(None);
                }
                is_past_start = false;
                if next_checkpoint_rev == Some(change.state_rev_after) {
                    let checkpoint_path =
                        bundle::build_checkpoint_path(root, change.state_rev_after);
                    start_bytes = Some(save::file::read_bytes(&checkpoint_path)?);
                    break 'bundles;
                }
            }
            if is_past_start {
                lines.push(line);
            } else {
                lines_before.push(line);
            }
        }
    }
    if lines.is_empty() {
        return Ok(None);
    }
    let mut save = match start_bytes.as_deref().or(base) {
        Some(bytes) => save::parse_bytes(bytes)?,
        None => save::parse_bytes(&bundle::read_base(root)?)?,
    };
    for line in lines_before.iter().rev() {
        if line.state_rev_after() > save.state_rev {
            save = apply_line(save, line)?;
        }
    }
    lines.reverse();
    Ok(Some(Stretch { lines, save }))
}

/// The first and last round past the last verification that ran under a `pack_rev` other than
/// `pack_rev`, so no verification can play them again. With none, every round counts as past
/// it.
pub(crate) fn find_unverified_rounds(
    lines: &[line::Line],
    base_pack_rev: &str,
    verified_ref: Option<&journal::refs::Verified>,
    pack_rev: &str,
) -> Option<(u64, u64)> {
    let mut line_pack_rev = base_pack_rev;
    let mut is_past_verified = verified_ref.is_none();
    find_round_span(lines, |change| {
        let is_unverified = is_past_verified && line_pack_rev != pack_rev;
        line_pack_rev = change.get_pack_rev().unwrap_or(line_pack_rev);
        is_past_verified |=
            verified_ref.is_some_and(|verified_ref| verified_ref.chain == change.chain);
        is_unverified
    })
}

/// The first and last round of the change lines `is_counted` keeps, in journal order.
pub(crate) fn find_round_span<'j>(
    lines: &'j [line::Line],
    mut is_counted: impl FnMut(&'j line::Change) -> bool,
) -> Option<(u64, u64)> {
    let changes = lines.iter().filter_map(|line| match line {
        line::Line::Change(change) if is_counted(change) => Some(change),
        _ => None,
    });
    let mut rounds = changes.flat_map(|change| change.rounds.iter().map(|round| round.round_index));
    let first = rounds.next()?;
    Some((first, rounds.last().unwrap_or(first)))
}
