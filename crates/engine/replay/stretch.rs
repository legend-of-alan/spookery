//! The stretch of the journal verification plays again, and the rounds no verification can play
//! again.

use std::path::Path;
use std::sync::Arc;

use super::{apply_record, Error};
use crate::format;
use crate::format::records::{self, ChangeRecord};
use crate::format::save;
use crate::game::Save;
use crate::loader;
use crate::session;
use crate::store::journal::{self, refs};
use crate::verifier;

/// The lines verification plays again, oldest first, and the save they start from.
pub(crate) struct Stretch {
    pub(crate) lines: Vec<records::Record>,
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
    let verified_ref = refs::read_verified_ref(root)?;
    let state_rev = session.world().state_rev;
    if (verified_ref.as_ref()).is_some_and(|verified_ref| verified_ref.state_rev == state_rev) {
        return Ok(None);
    }
    let Some(stretch) = find(root, verified_ref.as_ref(), None)? else {
        return Ok(None);
    };
    let Some(records::Record::Change(tip)) = stretch.lines.last() else {
        return Ok(None);
    };
    let last_round = stretch.lines.iter().rev().find_map(|record| match record {
        records::Record::Change(line) => line.rounds.last(),
        records::Record::Checkpoint(_) => None,
    });
    let reached_ref = format::refs::VerifiedRef {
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

/// Whether a stretch starts after `line`: it moved `pack_rev`, or it is the line
/// `verified_ref` names.
fn is_boundary(line: &ChangeRecord, verified_ref: Option<&format::refs::VerifiedRef>) -> bool {
    line.get_pack_rev().is_some()
        || verified_ref.is_some_and(|verified_ref| {
            verified_ref.state_rev == line.state_rev_after && verified_ref.chain == line.chain
        })
}

/// The lines past the last one `is_boundary` names, and the save they start from, rebuilt by
/// rows from the checkpoint before them, or, when there is none, from `base`, or the pack's base
/// when `base` is `None`. `None` when no line is past it. It reads the journal backward and stops
/// at that checkpoint.
pub(crate) fn find(
    root: &Path,
    verified_ref: Option<&format::refs::VerifiedRef>,
    base: Option<&[u8]>,
) -> Result<Option<Stretch>, Error> {
    let mut lines: Vec<records::Record> = Vec::new();
    let mut lines_before: Vec<records::Record> = Vec::new();
    let mut start_bytes: Option<Vec<u8>> = None;
    let mut is_past_start = true;
    let mut next_checkpoint_rev = None;
    'bundles: for (bundle, path) in journal::list_bundles(root)?.into_iter().rev() {
        for record in journal::read_one_bundle(&bundle, &path)?.into_iter().rev() {
            let line = match &record {
                records::Record::Change(line) => line,
                records::Record::Checkpoint(checkpoint) if is_past_start => {
                    next_checkpoint_rev = Some(checkpoint.state_rev);
                    continue;
                }
                records::Record::Checkpoint(checkpoint) => {
                    let checkpoint_path =
                        journal::build_checkpoint_path(root, checkpoint.state_rev);
                    start_bytes = Some(journal::read_save(&checkpoint_path)?);
                    break 'bundles;
                }
            };
            if is_past_start && is_boundary(line, verified_ref) {
                if lines.is_empty() {
                    return Ok(None);
                }
                is_past_start = false;
                if next_checkpoint_rev == Some(line.state_rev_after) {
                    let checkpoint_path =
                        journal::build_checkpoint_path(root, line.state_rev_after);
                    start_bytes = Some(journal::read_save(&checkpoint_path)?);
                    break 'bundles;
                }
            }
            if is_past_start {
                lines.push(record);
            } else {
                lines_before.push(record);
            }
        }
    }
    if lines.is_empty() {
        return Ok(None);
    }
    let mut save = match start_bytes.as_deref().or(base) {
        Some(bytes) => save::parse_bytes(bytes)?,
        None => save::parse_bytes(&journal::read_base(root)?)?,
    };
    for record in lines_before.iter().rev() {
        if record.state_rev_after() > save.state_rev {
            save = apply_record(save, record)?;
        }
    }
    lines.reverse();
    Ok(Some(Stretch { lines, save }))
}

/// The first and last round past the last verification that ran under a `pack_rev` other than
/// `pack_rev`, so no verification can play them again. With none, every round counts as past
/// it.
pub(crate) fn find_unverified_rounds(
    records: &[records::Record],
    base_pack_rev: &str,
    verified_ref: Option<&format::refs::VerifiedRef>,
    pack_rev: &str,
) -> Option<(u64, u64)> {
    let mut line_pack_rev = base_pack_rev;
    let mut is_past_verified = verified_ref.is_none();
    find_round_span(records, |line| {
        let is_unverified = is_past_verified && line_pack_rev != pack_rev;
        line_pack_rev = line.get_pack_rev().unwrap_or(line_pack_rev);
        is_past_verified |=
            verified_ref.is_some_and(|verified_ref| verified_ref.chain == line.chain);
        is_unverified
    })
}

/// The first and last round of the change lines `is_counted` keeps, in journal order.
pub(crate) fn find_round_span<'j>(
    records: &'j [records::Record],
    mut is_counted: impl FnMut(&'j ChangeRecord) -> bool,
) -> Option<(u64, u64)> {
    let lines = records.iter().filter_map(|record| match record {
        records::Record::Change(line) if is_counted(line) => Some(line),
        _ => None,
    });
    let mut rounds = lines.flat_map(|line| line.rounds.iter().map(|round| round.round_index));
    let first = rounds.next()?;
    Some((first, rounds.last().unwrap_or(first)))
}
