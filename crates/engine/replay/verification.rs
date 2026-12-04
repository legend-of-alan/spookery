//! Verify the journal: put its rows in from the base and check every hash, the chain, the
//! checkpoints and `state/save.yaml`, then play the rounds since the last pack change again.

use std::path::Path;
use std::sync::Arc;

use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::replay::{self, stretch};
use crate::store::bundle::{self, refs};
use crate::store::journal::line;
use crate::store::save;
use crate::verifier;
use crate::Reason;

#[derive(Debug)]
pub struct Report {
    pub state_rev: u64,
    pub applied: u64,
    /// The first and last round that ran under a pack the files no longer hash to, so verify
    /// did not play them again. Full verify fills it.
    pub unplayed_rounds: Option<(u64, u64)>,
    /// The first and last round past the last verification that no verification can play again,
    /// because the pack changed after them.
    pub unverified_rounds: Option<(u64, u64)>,
}

/// Read the journal, put its rows in from the base, and check every line, the checkpoints and
/// `state/save.yaml`. Then, when the pack files hash to the tip's `pack_rev`, play every round
/// since the last line that moved it again. A pack with neither a save nor a base is refused
/// `NOT_IN_SPEC`, with or without `from`.
pub fn run(pack: &Path, from: Option<&Path>) -> Result<Report, replay::Error> {
    if !pack.join("pack.yaml").is_file() {
        return Err(replay::Error::Reason(Reason::NotInSpec));
    }
    if !pack.join(save::FILE).exists() && !pack.join(bundle::BASE_FILE).exists() {
        return Err(replay::Error::Reason(Reason::NotInSpec));
    }
    let base = bundle::read_base(pack)?;
    let bundles = bundle::read_bundle_records(pack)?;
    let journal_entries = bundle::flatten_bundles(bundles.clone());
    if journal_entries.is_empty() && from.is_none() {
        check_save(pack, &journal_entries, &base)?;
        return Ok(Report {
            state_rev: replay::parse_state_rev(&base)?,
            applied: 0,
            unplayed_rounds: None,
            unverified_rounds: None,
        });
    }
    let from_save;
    let replay_base: &[u8] = match from {
        Some(from) => {
            from_save = save::file::read_bytes(&from.join(save::FILE))?;
            &from_save
        }
        None => {
            bundle::check_chain(&base, &bundles)?;
            &base
        }
    };
    let report = replay::apply_journal(pack, &journal_entries, replay_base, None)
        .map_err(|err| read_first_diverged_line(pack, err))?;
    if from.is_none() {
        check_bundle_starts(pack, &base, &bundles)?;
        check_save(pack, &journal_entries, &base)?;
    }
    let tip = save::parse_bytes(&report.now_yaml)?;
    let check_from_rev = if loader::hash(pack)? == tip.pack_rev {
        verify_rounds(pack, replay_base)?
    } else {
        u64::MAX
    };
    Ok(Report {
        state_rev: report.state_rev,
        applied: report.applied,
        unplayed_rounds: stretch::find_round_span(&journal_entries, |line| {
            line.state_rev_after <= check_from_rev
        }),
        unverified_rounds: read_unverified_rounds(pack, &journal_entries, &base)?,
    })
}

/// Check every chain hash, then replay the latest bundle from the checkpoint it starts at.
pub fn run_quick(pack: &Path) -> Result<Report, replay::Error> {
    let base = bundle::read_base(pack)?;
    let bundles = bundle::read_bundle_records(pack)?;
    bundle::check_chain(&base, &bundles)?;
    let journal_entries = bundle::flatten_bundles(bundles.clone());
    let Some((start, records)) = check_bundle_starts(pack, &base, &bundles)?.pop() else {
        check_save(pack, &journal_entries, &base)?;
        return Ok(Report {
            state_rev: replay::parse_state_rev(&base)?,
            applied: 0,
            unplayed_rounds: None,
            unverified_rounds: None,
        });
    };
    let (bundle, _) = bundles.last().expect("bundle");
    let replayed = replay_bundle(&start, records).map_err(|err| name_bundle(err, bundle));
    let end = check_bundle_end(pack, bundle, records, replayed)?;
    check_save(pack, &journal_entries, &base)?;
    let tip = save::parse_bytes(&end)?;
    Ok(Report {
        state_rev: tip.state_rev,
        applied: records
            .iter()
            .filter(|record| record.changes_state())
            .count() as u64,
        unplayed_rounds: None,
        unverified_rounds: read_unverified_rounds(pack, &journal_entries, &base)?,
    })
}

/// Play every round since the last line that moved `pack_rev` again under the pack's defs, from
/// the save the journal reaches there. `base` is the save the replay started from, used when no
/// checkpoint comes before that line. Gives back the `state_rev` the verification started from, as
/// the rounds up to it were not played again, or `u64::MAX` when no round is past that line.
fn verify_rounds(pack: &Path, base: &[u8]) -> Result<u64, replay::Error> {
    let Some(stretch) = stretch::find(pack, None, Some(base))? else {
        return Ok(u64::MAX);
    };
    let start_rev = stretch.save.state_rev;
    let defs = Arc::new(loader::run(pack)?);
    (verifier::run(&stretch.lines, stretch.save, defs)).map_err(replay::Divergence::from)?;
    Ok(start_rev)
}

/// The rounds past the last verification that ran under a `pack_rev` other than the files' hash.
/// `base` gives the `pack_rev` the journal started under.
pub(crate) fn read_unverified_rounds(
    pack: &Path,
    records: &[line::Record],
    base: &[u8],
) -> Result<Option<(u64, u64)>, replay::Error> {
    let verified_ref = refs::read_verified(pack)?;
    let base = save::parse_bytes(base)?;
    let pack_rev = loader::hash(pack)?;
    Ok(stretch::find_unverified_rounds(
        records,
        &base.pack_rev,
        verified_ref.as_ref(),
        &pack_rev,
    ))
}

type BundleStart<'j> = (Vec<u8>, &'j [line::Record]);

fn check_bundle_starts<'j>(
    pack: &Path,
    base: &[u8],
    bundles: &'j [(String, Vec<line::Record>)],
) -> Result<Vec<BundleStart<'j>>, replay::Error> {
    let mut starts = Vec::with_capacity(bundles.len());
    let mut current = base.to_vec();
    for (index, (bundle, records)) in bundles.iter().enumerate() {
        starts.push((current, records.as_slice()));
        if index + 1 == bundles.len() {
            break;
        }
        let Some(checkpoint) = line::find_latest_checkpoint(records) else {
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
        current =
            save::file::read_bytes(&bundle::build_checkpoint_path(pack, checkpoint.state_rev))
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
    records: &[line::Record],
    end: Result<Vec<u8>, replay::Error>,
) -> Result<Vec<u8>, replay::Error> {
    let end = end.map_err(|err| read_first_diverged_line(pack, err))?;
    if let Some(checkpoint) = line::find_latest_checkpoint(records) {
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

/// `err`, with a divergence's detail naming `bundle` after the line it names.
fn name_bundle(err: replay::Error, bundle: &str) -> replay::Error {
    match err {
        replay::Error::Diverged(mut diverged) => {
            diverged.detail = format!("{} in {bundle}", diverged.detail);
            diverged.into()
        }
        err => err,
    }
}

fn check_save(pack: &Path, records: &[line::Record], base: &[u8]) -> Result<(), replay::Error> {
    let live = save::file::read_bytes(&pack.join(save::FILE))?;
    let save = save::parse_bytes(&live)?;
    if records.is_empty() {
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
    if let Some(checkpoint) = line::find_latest_checkpoint(records) {
        if compute_blake2s_tagged(&live) != checkpoint.state_hash {
            let checkpoint_bytes =
                save::file::read_bytes(&bundle::build_checkpoint_path(pack, checkpoint.state_rev))
                    .ok();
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
    let live = save::file::read_bytes(&pack.join(save::FILE))
        .or_else(|_| save::file::read_bytes(&pack.join(bundle::BASE_FILE)))
        .unwrap_or_default();
    set_first_diverged_line(diverged, &live)
}

fn replay_bundle(start: &[u8], records: &[line::Record]) -> Result<Vec<u8>, replay::Error> {
    let mut now = save::parse_bytes(start)?;
    let mut changed = false;
    for record in records {
        now = replay::apply_record(now, record)?;
        changed |= record.changes_state();
    }
    if changed {
        Ok(save::emit(&now)?.into_bytes())
    } else {
        Ok(start.to_vec())
    }
}
