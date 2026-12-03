//! The stretch of the journal a rules check plays again, and the rounds no check can play again.

use std::path::Path;
use std::sync::Arc;

use super::{apply_record, verification, Error};
use crate::checker;
use crate::game::Save;
use crate::loader;
use crate::session;
use crate::store::journal;
use crate::store::records::{self, ChangeRecord, RulesCheckedRef};
use crate::store::save;

/// The lines a rules check plays again, oldest first, and the save they start from.
pub(crate) struct Stretch {
    pub(crate) lines: Vec<records::Record>,
    pub(crate) save: Save,
}

/// The rules check of `session`'s committed lines past the last check, or past the last line that
/// moved `pack_rev`, whichever is later. `None` when no line is past both, or when the pack files
/// no longer hash to the tip's `pack_rev`.
pub(crate) fn build<Lock>(
    session: &session::Session<Lock>,
) -> Result<Option<checker::RulesCheck>, Error> {
    let root = session.root();
    let pack_rev = &session.world().pack_rev;
    if loader::hash(root)? != *pack_rev {
        return Ok(None);
    }
    let checked_ref = journal::read_rules_checked_ref(root)?;
    let state_rev = session.world().state_rev;
    if (checked_ref.as_ref()).is_some_and(|checked_ref| checked_ref.state_rev == state_rev) {
        return Ok(None);
    }
    let read_base = || verification::read_base(root);
    let Some(stretch) = find_stretch(root, checked_ref.as_ref(), read_base)? else {
        return Ok(None);
    };
    let Some(records::Record::Change(tip)) = stretch.lines.last() else {
        return Ok(None);
    };
    let last_round = stretch.lines.iter().rev().find_map(|entry| match entry {
        records::Record::Change(line) => line.rounds.last(),
        records::Record::Checkpoint(_) => None,
    });
    let reached_ref = RulesCheckedRef {
        round_index: last_round.map_or(stretch.save.round_index, |round| round.round_index),
        state_rev: tip.state_rev_after,
        pack_rev: pack_rev.clone(),
        chain: tip.chain.clone(),
    };
    Ok(Some(checker::RulesCheck {
        lines: stretch.lines,
        save: stretch.save,
        defs: Arc::clone(session.defs()),
        reached_ref,
    }))
}

/// Whether a rules check starts after `line`: it moved `pack_rev`, or it is the line
/// `checked_ref` names.
pub(crate) fn starts_check(line: &ChangeRecord, checked_ref: Option<&RulesCheckedRef>) -> bool {
    line.get_pack_rev().is_some()
        || checked_ref.is_some_and(|checked_ref| {
            checked_ref.state_rev == line.state_rev_after && checked_ref.chain == line.chain
        })
}

/// The lines past the last one `starts_check` names, and the save they start from, rebuilt by
/// rows from the checkpoint before them, or from `read_base` when there is none. `None` when no
/// line is past it. It reads the journal backward and stops at that checkpoint.
pub(crate) fn find_stretch(
    root: &Path,
    checked_ref: Option<&RulesCheckedRef>,
    read_base: impl FnOnce() -> Result<Vec<u8>, Error>,
) -> Result<Option<Stretch>, Error> {
    let mut lines: Vec<records::Record> = Vec::new();
    let mut lines_before: Vec<records::Record> = Vec::new();
    let mut start_bytes: Option<Vec<u8>> = None;
    let mut is_past_start = true;
    let mut next_checkpoint_rev = None;
    'bundles: for (bundle, path) in journal::list_bundles(root)?.into_iter().rev() {
        for entry in journal::read_bundle_entries(&bundle, &path)?
            .into_iter()
            .rev()
        {
            let line = match &entry {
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
            if is_past_start && starts_check(line, checked_ref) {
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
                lines.push(entry);
            } else {
                lines_before.push(entry);
            }
        }
    }
    if lines.is_empty() {
        return Ok(None);
    }
    let start_bytes = match start_bytes {
        Some(bytes) => bytes,
        None => read_base()?,
    };
    let mut save = save::parse_bytes(&start_bytes)?;
    for entry in lines_before.iter().rev() {
        if entry.state_rev_after() > save.state_rev {
            save = apply_record(save, entry)?;
        }
    }
    lines.reverse();
    Ok(Some(Stretch { lines, save }))
}

/// The first and last round past the last rules check that ran under a `pack_rev` other than
/// `pack_rev`, so no rules check can play them again. With no check, every round counts as past
/// it.
pub(crate) fn find_unchecked_rounds(
    entries: &[records::Record],
    base_pack_rev: &str,
    checked_ref: Option<&RulesCheckedRef>,
    pack_rev: &str,
) -> Option<(u64, u64)> {
    let mut line_pack_rev = base_pack_rev;
    let mut is_past_check = checked_ref.is_none();
    find_round_span(entries, |line| {
        let is_unchecked = is_past_check && line_pack_rev != pack_rev;
        line_pack_rev = line.get_pack_rev().unwrap_or(line_pack_rev);
        is_past_check |= checked_ref.is_some_and(|checked_ref| checked_ref.chain == line.chain);
        is_unchecked
    })
}

/// The first and last round of the change lines `is_counted` keeps, in journal order.
pub(crate) fn find_round_span<'j>(
    entries: &'j [records::Record],
    mut is_counted: impl FnMut(&'j ChangeRecord) -> bool,
) -> Option<(u64, u64)> {
    let lines = entries.iter().filter_map(|entry| match entry {
        records::Record::Change(line) if is_counted(line) => Some(line),
        _ => None,
    });
    let mut rounds = lines.flat_map(|line| line.rounds.iter().map(|round| round.round_index));
    let first = rounds.next()?;
    Some((first, rounds.last().unwrap_or(first)))
}
