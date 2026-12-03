//! Verify the journal: put its rows in from the base and check every hash, the chain, the
//! checkpoints and `state/save.yaml`, then play the rounds since the last pack change again.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::checker;
use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::replay;
use crate::store::journal;
use crate::store::records;
use crate::store::save;
use crate::Reason;

#[derive(Debug)]
pub struct Report {
    pub state_rev: u64,
    pub applied: u64,
    /// The first and last round that ran under a pack the files no longer hash to, so verify
    /// did not play them again. Full verify fills it.
    pub unplayed_rounds: Option<(u64, u64)>,
    /// The first and last round past the last rules check that no rules check can play again,
    /// because the pack changed after them.
    pub unchecked_rounds: Option<(u64, u64)>,
}

/// Read the journal, put its rows in from the base, and check every line, the checkpoints and
/// `state/save.yaml`. Then, when the pack files hash to the tip's `pack_rev`, play every round
/// since the last line that moved it again. A pack with neither a save nor a base is refused
/// `NOT_IN_SPEC`, with or without `from`.
pub fn run(pack: &Path, from: Option<&Path>) -> Result<Report, replay::Error> {
    if !pack.join("pack.yaml").is_file() {
        return Err(replay::Error::Reason(Reason::NotInSpec));
    }
    if !pack.join(save::FILE).exists() && !pack.join(journal::BASE).exists() {
        return Err(replay::Error::Reason(Reason::NotInSpec));
    }
    let bundles = journal::read_bundle_records(pack)?;
    let journal_entries = journal::flatten_bundles(&bundles);
    if journal_entries.is_empty() && from.is_none() {
        let base = read_base(pack)?;
        check_save(pack, &journal_entries, &base)?;
        return Ok(Report {
            state_rev: replay::parse_state_rev(&base)?,
            applied: 0,
            unplayed_rounds: None,
            unchecked_rounds: None,
        });
    }
    let report = replay::apply_journal(pack, &journal_entries, from, None)
        .map_err(|err| read_first_diverged_line(pack, err))?;
    if from.is_none() {
        journal::check_chain(pack, &bundles)?;
        let base = read_base(pack)?;
        check_bundle_starts(pack, &base, &bundles)?;
        check_save(pack, &journal_entries, &base)?;
    }
    let tip = save::parse_bytes(&report.now_yaml)?;
    let start_rev = find_last_pack_rev_change(&journal_entries);
    let pack_matches = loader::hash(pack)? == tip.pack_rev;
    if pack_matches {
        check_rules(pack, &journal_entries, from, start_rev)?;
    }
    let check_from_rev = if pack_matches { start_rev } else { u64::MAX };
    Ok(Report {
        state_rev: report.state_rev,
        applied: report.applied,
        unplayed_rounds: find_round_span(&journal_entries, |line| {
            line.state_rev_after <= check_from_rev
        }),
        unchecked_rounds: read_unchecked_rounds(pack, &journal_entries, &tip.pack_rev)?,
    })
}

/// Check every chain hash, then replay the latest bundle from the checkpoint it starts at.
pub fn run_quick(pack: &Path) -> Result<Report, replay::Error> {
    let bundles = journal::read_bundle_records(pack)?;
    journal::check_chain(pack, &bundles)?;
    let journal_entries = journal::flatten_bundles(&bundles);
    let base = read_base(pack)?;
    let Some((start, entries)) = check_bundle_starts(pack, &base, &bundles)?.pop() else {
        check_save(pack, &journal_entries, &base)?;
        return Ok(Report {
            state_rev: replay::parse_state_rev(&base)?,
            applied: 0,
            unplayed_rounds: None,
            unchecked_rounds: None,
        });
    };
    let (bundle, _) = bundles.last().expect("bundle");
    let end = check_bundle_end(pack, bundle, entries, replay_bundle(&start, entries))?;
    check_save(pack, &journal_entries, &base)?;
    let tip = save::parse_bytes(&end)?;
    Ok(Report {
        state_rev: tip.state_rev,
        applied: entries.iter().filter(|entry| entry.changes_state()).count() as u64,
        unplayed_rounds: None,
        unchecked_rounds: read_unchecked_rounds(pack, &journal_entries, &tip.pack_rev)?,
    })
}

/// The `state_rev` the rules check starts from: that of the last line that moved `pack_rev`, or
/// 0 when none did.
fn find_last_pack_rev_change(entries: &[records::Record]) -> u64 {
    let moves_pack_rev = |entry: &&records::Record| match entry {
        records::Record::Change(line) => line.get_pack_rev().is_some(),
        records::Record::Checkpoint(_) => false,
    };
    (entries.iter().rev().find(moves_pack_rev)).map_or(0, records::Record::state_rev_after)
}

/// Play every round past `start_rev` again under the pack's defs, from the save the journal
/// reaches at `start_rev`.
fn check_rules(
    pack: &Path,
    entries: &[records::Record],
    from: Option<&Path>,
    start_rev: u64,
) -> Result<(), replay::Error> {
    let start_report = replay::apply_journal(pack, entries, from, Some(start_rev))?;
    let start = save::parse_bytes(&start_report.now_yaml)?;
    let lines: Vec<records::Record> = (entries.iter())
        .filter(|entry| entry.state_rev_after() > start.state_rev)
        .cloned()
        .collect();
    let defs = Arc::new(loader::run(pack)?);
    checker::run(&lines, start, defs).map_err(|failure| replay::Divergence::from(failure).into())
}

/// The first and last round of the change lines `is_counted` keeps.
fn find_round_span(
    entries: &[records::Record],
    is_counted: impl Fn(&records::ChangeRecord) -> bool,
) -> Option<(u64, u64)> {
    let lines = entries.iter().filter_map(|entry| match entry {
        records::Record::Change(line) if is_counted(line) => Some(line),
        _ => None,
    });
    let mut rounds = lines.flat_map(|line| line.rounds.iter().map(|round| round.round_index));
    let first = rounds.next()?;
    Some((first, rounds.last().unwrap_or(first)))
}

/// The rounds past the last rules check that ran under a `pack_rev` other than the files' hash.
pub(crate) fn read_unchecked_rounds(
    pack: &Path,
    entries: &[records::Record],
    tip_pack_rev: &str,
) -> Result<Option<(u64, u64)>, replay::Error> {
    let checked_ref = journal::read_rules_checked_ref(pack)?;
    let base = save::parse_bytes(&read_base(pack)?)?;
    let pack_rev = loader::hash(pack).unwrap_or_else(|_| tip_pack_rev.to_string());
    Ok(replay::find_unchecked_rounds(
        entries,
        &base.pack_rev,
        checked_ref.as_ref(),
        &pack_rev,
    ))
}

type BundleStart<'j> = (Vec<u8>, &'j [records::Record]);

fn check_bundle_starts<'j>(
    pack: &Path,
    base: &[u8],
    bundles: &'j [(String, Vec<records::Record>)],
) -> Result<Vec<BundleStart<'j>>, replay::Error> {
    let mut starts = Vec::with_capacity(bundles.len());
    let mut current = base.to_vec();
    for (index, (bundle, entries)) in bundles.iter().enumerate() {
        starts.push((current, entries.as_slice()));
        if index + 1 == bundles.len() {
            break;
        }
        let Some(checkpoint) = journal::find_latest_checkpoint(entries) else {
            return Err(replay::Divergence::new(
                replay::DivergenceKind::Checkpoint,
                0,
                None,
                format!("{bundle}: a closed bundle has no checkpoint"),
            )
            .into());
        };
        let diverged = |detail: &str| {
            replay::build_checkpoint_divergence(
                checkpoint.state_rev,
                checkpoint.round_index,
                format!("{bundle}: {detail}"),
            )
        };
        current = fs::read(journal::build_checkpoint_path(pack, checkpoint.state_rev))
            .map_err(|_| diverged("missing snapshot"))?;
        if compute_blake2s_tagged(&current) != checkpoint.state_hash {
            return Err(diverged("state hash differed")
                .with_replayed_bytes(current)
                .into());
        }
    }
    Ok(starts)
}

fn check_bundle_end(
    pack: &Path,
    bundle: &str,
    entries: &[records::Record],
    end: Result<Vec<u8>, replay::Error>,
) -> Result<Vec<u8>, replay::Error> {
    let end = end.map_err(|err| read_first_diverged_line(pack, err))?;
    if let Some(checkpoint) = journal::find_latest_checkpoint(entries) {
        if compute_blake2s_tagged(&end) != checkpoint.state_hash {
            let detail = format!("{bundle}: state hash differed");
            return Err(replay::build_checkpoint_divergence(
                checkpoint.state_rev,
                checkpoint.round_index,
                detail,
            )
            .with_replayed_bytes(end)
            .into());
        }
    }
    Ok(end)
}

fn check_save(pack: &Path, entries: &[records::Record], base: &[u8]) -> Result<(), replay::Error> {
    let live = journal::read_save(&pack.join(save::FILE))?;
    let save = save::parse_bytes(&live)?;
    if entries.is_empty() {
        let canonical = save::emit(&save)?.into_bytes();
        if live != canonical {
            let diverged = replay::Divergence::new(
                replay::DivergenceKind::Save,
                save.state_rev,
                None,
                Reason::HandEdit.as_str(),
            );
            return Err(set_first_diverged_line(
                diverged.with_replayed_bytes(canonical),
                &live,
            ));
        }
    }
    if let Some(checkpoint) = journal::find_latest_checkpoint(entries) {
        if compute_blake2s_tagged(&live) != checkpoint.state_hash {
            let checkpoint_bytes =
                fs::read(journal::build_checkpoint_path(pack, checkpoint.state_rev)).ok();
            let diverged = replay::Divergence {
                replayed_bytes: checkpoint_bytes,
                ..replay::Divergence::new(
                    replay::DivergenceKind::Save,
                    checkpoint.state_rev,
                    Some(checkpoint.round_index),
                    "state hash differed",
                )
            };
            return Err(set_first_diverged_line(diverged, &live));
        }
    } else if live != base {
        let diverged = replay::Divergence::new(
            replay::DivergenceKind::Save,
            save.state_rev,
            None,
            "state hash differed",
        );
        return Err(set_first_diverged_line(
            diverged.with_replayed_bytes(base.to_vec()),
            &live,
        ));
    }
    Ok(())
}

/// Name the first line of `live` that differs from the replayed bytes.
fn set_first_diverged_line(mut diverged: replay::Divergence, live: &[u8]) -> replay::Error {
    diverged.save_line = diverged.replayed_bytes.as_deref().and_then(|replayed| {
        let live_text = std::str::from_utf8(live).ok()?;
        let replayed_text = std::str::from_utf8(replayed).ok()?;
        save::find_first_diverged_line(live_text, replayed_text)
    });
    diverged.into()
}

/// A replay divergence names the first differing line of the save, or of the base without one.
fn read_first_diverged_line(pack: &Path, err: replay::Error) -> replay::Error {
    let replay::Error::Diverged(diverged) = err else {
        return err;
    };
    let live = fs::read(pack.join(save::FILE))
        .or_else(|_| fs::read(pack.join(journal::BASE)))
        .unwrap_or_default();
    set_first_diverged_line(diverged, &live)
}

/// The base the journal starts from: `journal/base.yaml`, or `save.yaml` before the first
/// checkpoint writes it.
pub(crate) fn read_base(pack: &Path) -> Result<Vec<u8>, replay::Error> {
    let base = pack.join(journal::BASE);
    if base.exists() {
        return Ok(journal::read_save(&base)?);
    }
    Ok(journal::read_save(&pack.join(save::FILE))?)
}

fn replay_bundle(start: &[u8], entries: &[records::Record]) -> Result<Vec<u8>, replay::Error> {
    let mut now = save::parse_bytes(start)?;
    let mut changed = false;
    for entry in entries {
        now = replay::apply_record(now, entry)?;
        changed |= entry.changes_state();
    }
    if changed {
        Ok(save::emit(&now)?.into_bytes())
    } else {
        Ok(start.to_vec())
    }
}
