//! Verify the journal: put its rows in from the base and check every hash, the checkpoints and
//! `state/save.yaml`, then play the rounds since the last pack change again.

use std::path::Path;
use std::sync::Arc;

use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::storage::bundle;
use crate::storage::journal::divergence::{self, Divergence};
use crate::storage::journal::line;
use crate::storage::lock;
use crate::storage::recovery;
use crate::storage::save;
use crate::verification::{self, rounds, stretch};
use crate::Reason;

/// Read the journal, put its rows in from the base, and check every line, the checkpoints and
/// `state/save.yaml`. Then, when the pack files hash to the tip's `pack_rev`, play every round
/// since the last line that moved it again. A pack with neither a save nor a base is refused
/// `NOT_IN_SPEC`, with or without `from`. It holds the read lock, so a commit waits for it.
pub fn run(pack: &Path, from: Option<&Path>) -> Result<verification::Report, divergence::Error> {
    if !pack.join("pack.yaml").is_file() {
        return Err(divergence::Error::Reason(Reason::NotInSpec));
    }
    if !pack.join(save::FILE).exists() && !pack.join(bundle::BASE_FILE).exists() {
        return Err(divergence::Error::Reason(Reason::NotInSpec));
    }
    let _read_guard = lock::take_read(pack)?;
    let base = bundle::read_base(pack)?;
    let bundles = bundle::read_lines_by_file(pack)?;
    let lines = bundle::flatten(bundles.clone());
    if lines.is_empty() && from.is_none() {
        check_save(pack, &lines, &base)?;
        return Ok(verification::Report {
            state_rev: save::parse_bytes(&base)?.state_rev,
            change_line_count: 0,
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
        None => &base,
    };
    let report = line::apply_journal(&lines, replay_base, None)
        .map_err(|err| read_first_diverged_line(pack, err))?;
    if from.is_none() {
        check_bundle_starts(pack, &base, &bundles)?;
        check_save(pack, &lines, &base)?;
    }
    let tip = save::parse_bytes(&report.replayed_yaml)?;
    let check_from_rev = if loader::hash(pack)? == tip.pack_rev {
        verify_rounds(pack, replay_base)?
    } else {
        u64::MAX
    };
    Ok(verification::Report {
        state_rev: report.state_rev,
        change_line_count: report.change_line_count,
        unplayed_rounds: stretch::find_round_range(&lines, |change| {
            change.state_rev_after <= check_from_rev
        }),
        unverified_rounds: read_unverified_rounds(pack, &lines, &base)?,
    })
}

/// Check that no line is missing, then replay the latest bundle from the checkpoint it starts at.
/// It holds the read lock, so a commit waits for it.
pub fn run_quick(pack: &Path) -> Result<verification::Report, divergence::Error> {
    let _read_guard = lock::take_read(pack)?;
    let base = bundle::read_base(pack)?;
    let bundles = bundle::read_lines_by_file(pack)?;
    let lines = bundle::flatten(bundles.clone());
    let base_rev = save::parse_bytes(&base)?.state_rev;
    line::check_sequence(&lines, base_rev, None, &base)?;
    let Some((start, last_bundle_lines)) = check_bundle_starts(pack, &base, &bundles)?.pop() else {
        check_save(pack, &lines, &base)?;
        return Ok(verification::Report {
            state_rev: base_rev,
            change_line_count: 0,
            unplayed_rounds: None,
            unverified_rounds: None,
        });
    };
    let (bundle, _) = bundles.last().expect("bundle");
    let replayed = replay_bundle(&start, last_bundle_lines).map_err(|err| name_bundle(err, bundle));
    let end = check_bundle_end(pack, bundle, last_bundle_lines, replayed)?;
    check_save(pack, &lines, &base)?;
    let tip = save::parse_bytes(&end)?;
    Ok(verification::Report {
        state_rev: tip.state_rev,
        change_line_count: last_bundle_lines
            .iter()
            .filter(|line| line.changes_state())
            .count() as u64,
        unplayed_rounds: None,
        unverified_rounds: read_unverified_rounds(pack, &lines, &base)?,
    })
}

/// Play every round since the last line that moved `pack_rev` again under the pack's defs, from
/// the save the journal reaches there. `base` is the save the replay started from, used when no
/// checkpoint comes before that line. Gives back the `state_rev` the verification started from, as
/// the rounds up to it were not played again, or `u64::MAX` when no round is past that line.
fn verify_rounds(pack: &Path, base: &[u8]) -> Result<u64, divergence::Error> {
    let Some(stretch) = stretch::find(pack, bundle::read_newest_first(pack)?, None, Some(base))?
    else {
        return Ok(u64::MAX);
    };
    let start_rev = stretch.save.state_rev;
    let defs = Arc::new(loader::run(pack)?);
    rounds::run(&stretch.lines, stretch.save, defs)?;
    Ok(start_rev)
}

/// The rounds past the last verification that ran under a `pack_rev` other than the files' hash.
/// `base` gives the `pack_rev` the journal started under.
pub(crate) fn read_unverified_rounds(
    pack: &Path,
    lines: &[line::Line],
    base: &[u8],
) -> Result<Option<(u64, u64)>, divergence::Error> {
    let verified_ref = bundle::refs::read_verified(pack)?;
    let base = save::parse_bytes(base)?;
    let pack_rev = loader::hash(pack)?;
    Ok(stretch::find_unverified_rounds(
        lines,
        &base,
        verified_ref.as_ref(),
        &pack_rev,
    ))
}

type BundleStart<'j> = (Vec<u8>, &'j [line::Line]);

fn check_bundle_starts<'j>(
    pack: &Path,
    base: &[u8],
    bundles: &'j [(String, Vec<line::Line>)],
) -> Result<Vec<BundleStart<'j>>, divergence::Error> {
    let mut starts = Vec::with_capacity(bundles.len());
    let mut current = base.to_vec();
    for (index, (bundle, lines)) in bundles.iter().enumerate() {
        starts.push((current, lines.as_slice()));
        if index + 1 == bundles.len() {
            break;
        }
        let Some(checkpoint) = line::find_latest_checkpoint(lines) else {
            return Err(Divergence::new(
                divergence::Kind::Checkpoint,
                0,
                None,
                format!("{bundle}: a closed bundle has no checkpoint"),
            )
            .into());
        };
        let build_divergence = |detail: &str| {
            divergence::build_for_checkpoint(
                checkpoint.state_rev,
                checkpoint.round_index,
                format!("{bundle}: {detail}"),
            )
        };
        current =
            save::file::read_bytes(&bundle::build_checkpoint_path(pack, checkpoint.state_rev))
                .map_err(|_| build_divergence("missing checkpoint"))?;
        if compute_blake2s_tagged(&current) != checkpoint.state_hash {
            return Err(build_divergence("state hash differed")
                .with_replayed_bytes(current)
                .into());
        }
    }
    Ok(starts)
}

fn check_bundle_end(
    pack: &Path,
    bundle: &str,
    lines: &[line::Line],
    end: Result<Vec<u8>, divergence::Error>,
) -> Result<Vec<u8>, divergence::Error> {
    let end = end.map_err(|err| read_first_diverged_line(pack, err))?;
    if let Some(checkpoint) = line::find_latest_checkpoint(lines) {
        if compute_blake2s_tagged(&end) != checkpoint.state_hash {
            let detail = format!("{bundle}: state hash differed");
            return Err(divergence::build_for_checkpoint(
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
fn name_bundle(err: divergence::Error, bundle: &str) -> divergence::Error {
    match err {
        divergence::Error::Diverged(mut divergence) => {
            divergence.detail = format!("{} in {bundle}", divergence.detail);
            divergence.into()
        }
        err => err,
    }
}

/// Check `save.yaml` against the latest checkpoint, or the base before the first one. A save that
/// parses but differs from the checkpoint passes when `recovery::rebuild_lost_save` would replace
/// it.
fn check_save(pack: &Path, lines: &[line::Line], base: &[u8]) -> Result<(), divergence::Error> {
    let live = save::file::read_bytes(&pack.join(save::FILE))?;
    let save = save::parse_bytes(&live)?;
    if lines.is_empty() {
        let canonical = save::emit(&save)?.into_bytes();
        if live != canonical {
            let divergence = Divergence::new(
                divergence::Kind::Save,
                save.state_rev,
                None,
                Reason::HandEdit.as_str(),
            );
            return Err(set_save_yaml_line(
                divergence.with_replayed_bytes(canonical),
                &live,
            ));
        }
    }
    if let Some(checkpoint) = line::find_latest_checkpoint(lines) {
        if compute_blake2s_tagged(&live) != checkpoint.state_hash {
            if recovery::rebuild_lost_save(pack)?.is_some() {
                return Ok(());
            }
            let checkpoint_bytes =
                save::file::read_bytes(&bundle::build_checkpoint_path(pack, checkpoint.state_rev))
                    .ok();
            let divergence = Divergence {
                replayed_bytes: checkpoint_bytes,
                ..Divergence::new(
                    divergence::Kind::Save,
                    checkpoint.state_rev,
                    Some(checkpoint.round_index),
                    "state hash differed",
                )
            };
            return Err(set_save_yaml_line(divergence, &live));
        }
    } else if live != base {
        let divergence = Divergence::new(
            divergence::Kind::Save,
            save.state_rev,
            None,
            "state hash differed",
        );
        return Err(set_save_yaml_line(
            divergence.with_replayed_bytes(base.to_vec()),
            &live,
        ));
    }
    Ok(())
}

/// Name the first line of `live` that differs from the replayed bytes.
fn set_save_yaml_line(mut divergence: Divergence, live: &[u8]) -> divergence::Error {
    divergence.save_yaml_line = divergence.replayed_bytes.as_deref().and_then(|replayed| {
        let live_text = std::str::from_utf8(live).ok()?;
        let replayed_text = std::str::from_utf8(replayed).ok()?;
        save::find_first_diverged_line(live_text, replayed_text)
    });
    divergence.into()
}

/// A replay divergence names the first differing line of the save, or of the base without one.
fn read_first_diverged_line(pack: &Path, err: divergence::Error) -> divergence::Error {
    let divergence::Error::Diverged(divergence) = err else {
        return err;
    };
    let live = save::file::read_bytes(&pack.join(save::FILE))
        .or_else(|_| save::file::read_bytes(&pack.join(bundle::BASE_FILE)))
        .unwrap_or_default();
    set_save_yaml_line(divergence, &live)
}

fn replay_bundle(start: &[u8], lines: &[line::Line]) -> Result<Vec<u8>, divergence::Error> {
    let mut replayed_save = save::parse_bytes(start)?;
    let mut changed = false;
    for line in lines {
        replayed_save = line.apply(replayed_save)?;
        changed |= line.changes_state();
    }
    if changed {
        Ok(save::emit(&replayed_save)?.into_bytes())
    } else {
        Ok(start.to_vec())
    }
}
