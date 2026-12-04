//! Open a pack at the journal tip: repair a crash, replay the open bundle, and check the tip.

use std::path::Path;

use crate::game;
use crate::replay;
use crate::session::{self, Session};
use crate::store::journal::divergence::Divergence;
use crate::store::lock_guard::PackGuard;
use crate::store::save;
use crate::verifier;
use crate::Reason;

/// Open the pack at the journal tip, then run the verification a crash missed, if one did. A failed
/// verification is given back with the session. `save.yaml` stays the last checkpoint.
pub fn resume(root: &Path, guard: PackGuard) -> Result<(Session, Option<Divergence>), Reason> {
    let session = load_tip(root, &guard)?.with_lock(guard);
    let world = session.world();
    tracing::info!(
        pack_rev = world.pack_rev.as_str(),
        state_rev = world.state_rev,
        round_index = world.round_index,
        world_time = world.world_time,
        "pack opened"
    );
    let divergence = run_verification(&session)?;
    Ok((session, divergence))
}

/// Close `session`: commit its pending line, then run the verification of the lines past the last
/// verified one, if the pack files still hash to the tip's `pack_rev`. A failed verification is
/// given back, and the session stays usable.
pub fn close(session: &mut Session) -> Result<Option<Divergence>, Reason> {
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
fn run_verification(session: &Session) -> Result<Option<Divergence>, Reason> {
    match build_verification(session)? {
        Some(verification) => session.record_verification(verification.run()),
        None => Ok(None),
    }
}

/// Open the pack at the journal tip. `save.yaml` stays the last checkpoint.
/// Lines after that checkpoint are in the open bundle, so closed bundles stay unread.
/// The caller holds the pack lock, so a crash is repaired and the latest checkpoint written.
fn load_tip(root: &Path, guard: &PackGuard) -> Result<Session<()>, Reason> {
    choose_seed(root, guard)?;
    restore_save(root, guard)?;
    let session = replay::open_tip(root)?;
    session.write_latest_checkpoint(guard)?;
    Ok(session)
}

/// Write a fresh dice seed into `save.yaml` when it has none and the journal is still empty,
/// so the first round, and replay from the base save, roll from it. A seed already there stays.
pub(crate) fn choose_seed(root: &Path, guard: &PackGuard) -> Result<(), replay::Error> {
    let Some(mut file_save) = replay::read_unseeded_save(root)? else {
        return Ok(());
    };
    file_save.seed = uuid::Uuid::new_v4().simple().to_string();
    let text = save::emit(&file_save)?;
    Ok(session::write_save_file(root, text.as_bytes(), guard)?)
}

/// The journal tip's instance in memory and unchecked, built from the latest checkpoint and the
/// open bundle's lines past it. Migrate checks it after its changes. The caller holds the pack
/// lock, so a crash is repaired first and the latest checkpoint written after.
pub(crate) fn load_tip_unchecked(
    root: &Path,
    guard: &PackGuard,
) -> Result<game::Instance, replay::Error> {
    restore_save(root, guard)?;
    let session = replay::open_tip_unchecked(root)?;
    session.write_latest_checkpoint(guard)?;
    Ok(session.into_instance())
}

/// Put the latest checkpoint back in `save.yaml` when it should hold it and does not, as
/// `replay::rebuild_lost_save` decides.
fn restore_save(root: &Path, guard: &PackGuard) -> Result<(), replay::Error> {
    if let Some(bytes) = replay::rebuild_lost_save(root)? {
        session::write_save_file(root, &bytes, guard)?;
    }
    Ok(())
}
