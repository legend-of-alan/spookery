//! Open a pack at the journal tip: repair a crash, replay the open bundle, and check the tip.

use std::path::Path;

use crate::game;
use crate::hash;
use crate::replay;
use crate::session::Session;
use crate::store::durability;
use crate::store::journal::{self, refs};
use crate::store::lock::{self, PackGuard};
use crate::store::records;
use crate::store::rows;
use crate::store::save;
use crate::verifier;
use crate::Reason;

/// Open the pack at the journal tip, then run the verification a crash missed, if one did. A failed
/// verification is given back with the session. `save.yaml` stays the last checkpoint.
pub fn resume(
    root: &Path,
    guard: PackGuard,
) -> Result<(Session, Option<verifier::Failure>), Reason> {
    let session = load_tip(root, &guard)?.with_lock(guard);
    let world = session.world();
    tracing::info!(
        pack_rev = world.pack_rev.as_str(),
        state_rev = world.state_rev,
        round_index = world.round_index,
        world_time = world.world_time,
        "pack opened"
    );
    let failure = run_verification(&session)?;
    Ok((session, failure))
}

/// Close `session`: commit its pending line, then run the verification of the lines past the last
/// verified one, if the pack files still hash to the tip's `pack_rev`. A failed verification is
/// given back, and the session stays usable.
pub fn close(session: &mut Session) -> Result<Option<verifier::Failure>, Reason> {
    session.commit_pending()?;
    run_verification(session)
}

/// The verification of `session`'s committed lines past the last verified one, to run on any
/// thread and give back to `Session::record_verification`. `None` when there is nothing to verify,
/// or the pack files no longer hash to the tip's `pack_rev`.
pub fn build_verification(session: &Session) -> Result<Option<verifier::Verification>, Reason> {
    Ok(replay::stretch::build_verification(session)?)
}

/// Run the verification of `session`'s committed lines past the last verified one on this thread,
/// and record it.
fn run_verification(session: &Session) -> Result<Option<verifier::Failure>, Reason> {
    match build_verification(session)? {
        Some(verification) => session.record_verification(verification.run()),
        None => Ok(None),
    }
}

/// Open the pack at the journal tip and write nothing, so the pack lock is not needed.
/// A read guard waits out a write in progress and drops once the session is built.
/// A crash the writer has not recovered is read as it stands.
///
/// A peeked session holds no lock, so it cannot play a round:
///
/// ```compile_fail
/// # let root = std::path::Path::new("pack");
/// let presence = spookery_engine::Presence::default();
/// spookery_engine::startup::peek(root).unwrap().play(&presence, "");
/// ```
pub fn peek(root: &Path) -> Result<Session<()>, Reason> {
    let _read = lock::take_read(root)?;
    Ok(peek_tip(root)?)
}

/// The host text at the journal tip: effect rows from the journal, then the meter rows.
/// One read guard covers the session and the journal read, so both come from one save.
pub fn peek_digest(root: &Path) -> Result<String, Reason> {
    let _read = lock::take_read(root)?;
    replay::read_digest(&peek_tip(root)?)
}

/// Open the pack at the journal tip. `save.yaml` stays the last checkpoint.
/// Records after that checkpoint are in the open bundle, so closed bundles stay unread.
/// The caller holds the pack lock, so a crash is repaired and the checkpoint committed.
fn load_tip(pack: &Path, guard: &PackGuard) -> Result<Session<()>, Reason> {
    choose_seed(pack, guard)?;
    rebuild_save(pack, guard)?;
    let session = peek_tip(pack)?;
    let write_guard = lock::take_write(pack, guard)?;
    crate::store::write_latest_checkpoint(pack, session.world(), &write_guard)?;
    Ok(session)
}

/// Write a fresh dice seed into `save.yaml` when it has none and the journal is still empty,
/// so the first round, and replay from the base save, roll from it. A seed already there stays.
pub(crate) fn choose_seed(pack: &Path, guard: &PackGuard) -> Result<(), replay::Error> {
    if refs::read_latest_checkpoint(pack)?.is_some() || journal::find_open_bundle(pack).is_some() {
        return Ok(());
    }
    let save_path = pack.join(save::FILE);
    let mut file_save = save::parse_bytes(&journal::read_save(&save_path)?)?;
    if !file_save.seed.is_empty() {
        return Ok(());
    }
    file_save.seed = uuid::Uuid::new_v4().simple().to_string();
    let _write = lock::take_write(pack, guard)?;
    let text = save::emit(&file_save)?;
    Ok(durability::write_atomic(&save_path, text.as_bytes())?)
}

/// The journal tip in memory. Writes nothing.
fn peek_tip(pack: &Path) -> Result<Session<()>, replay::Error> {
    let (session, applied) = replay::apply_open_records(replay::open(pack)?)?;
    if applied {
        let has_round = journal::has_round(pack, session.world().round_index)?;
        save::check::run(session.defs(), session.world(), has_round)?;
    }
    Ok(session)
}

/// The journal tip's instance in memory and unchecked, built from the latest checkpoint and the
/// open bundle's records past it. Migrate checks it after its changes.
pub(crate) fn load_tip_unchecked(
    pack: &Path,
    guard: &PackGuard,
) -> Result<game::Instance, replay::Error> {
    rebuild_save(pack, guard)?;
    let bytes = journal::read_save(&pack.join(save::FILE))?;
    let defs = std::sync::Arc::new(crate::loader::run(pack)?);
    let session = Session::from_parts(pack, save::parse_bytes(&bytes)?, defs)?;
    let (session, _) = replay::apply_open_records(session)?;
    let write_guard = lock::take_write(pack, guard)?;
    crate::store::write_latest_checkpoint(pack, session.world(), &write_guard)?;
    Ok(session.into_instance())
}

/// Whether `text`, a save at the checkpoint `state_rev` that differs from it, is a hand edit
/// that the migrate line after the checkpoint already holds: migrate wrote its line, then a crash
/// came before it put the checkpoint back. Putting that line's rows in gives the same save from
/// `text` as from the checkpoint.
fn is_left_by_migrate(pack: &Path, text: &str, state_rev: u64) -> Result<bool, replay::Error> {
    let records = journal::read_records(pack)?;
    let migrate = records.iter().find_map(|record| match record {
        records::Record::Change(line)
            if line.state_rev_before == state_rev && line.rounds.is_empty() =>
        {
            Some(line)
        }
        _ => None,
    });
    let Some(migrate) = migrate else {
        return Ok(false);
    };
    let Ok(bytes) = journal::read_save(&journal::build_checkpoint_path(pack, state_rev)) else {
        return Ok(false);
    };
    let checkpoint = save::parse_bytes(&bytes)?;
    let put_in = |save: crate::game::Save| {
        let save = rows::apply(save, &migrate.rows, &migrate.entries).ok()?;
        save::emit(&save).ok()
    };
    Ok(put_in(checkpoint).is_some_and(|from_checkpoint| {
        save::parse(text).ok().and_then(put_in) == Some(from_checkpoint)
    }))
}

fn rebuild_save(pack: &Path, guard: &PackGuard) -> Result<(), replay::Error> {
    let Some(latest_checkpoint_ref) = refs::read_latest_checkpoint(pack)? else {
        return Ok(());
    };
    let save_path = pack.join(save::FILE);
    match journal::read_save(&save_path) {
        Ok(bytes) => {
            if hash::compute_blake2s_tagged(&bytes) == latest_checkpoint_ref.state_hash {
                return Ok(());
            }
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if let Ok(file_save) = save::parse(text) {
                    let at_checkpoint = file_save.state_rev == latest_checkpoint_ref.state_rev;
                    let is_hand_edit = at_checkpoint
                        || save::emit(&file_save)
                            .map(|emitted| emitted.into_bytes())
                            .ok()
                            .as_deref()
                            != Some(bytes.as_slice());
                    let state_rev = latest_checkpoint_ref.state_rev;
                    if is_hand_edit
                        && !(at_checkpoint && is_left_by_migrate(pack, text, state_rev)?)
                    {
                        return Ok(());
                    }
                }
            }
        }
        Err(Reason::NotInSpec) => {}
        Err(reason) => return Err(reason.into()),
    }
    let records = journal::read_records(pack)?;
    let base = journal::read_base(pack)?;
    let report =
        replay::apply_journal(pack, &records, &base, Some(latest_checkpoint_ref.state_rev))?;
    if hash::compute_blake2s_tagged(&report.now_yaml) != latest_checkpoint_ref.state_hash {
        return Err(replay::build_checkpoint_divergence(
            latest_checkpoint_ref.state_rev,
            latest_checkpoint_ref.round_index,
            "state hash differed",
        )
        .with_replayed_bytes(report.now_yaml)
        .into());
    }
    let _write = lock::take_write(pack, guard)?;
    Ok(durability::write_atomic(&save_path, &report.now_yaml)?)
}
