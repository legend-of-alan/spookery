//! Open a pack at the journal tip: repair a crash, put the open bundle's lines in, and check the
//! tip. It also opens the tip without writing, for `peek` and the digest.

pub(crate) mod save_file;

use std::path::Path;
use std::sync::Arc;

use crate::game::{self, Save};
use crate::loader;
use crate::session::{self, Session};
use crate::store;
use crate::store::journal::divergence::{self, Divergence};
use crate::store::journal::line;
use crate::store::lock;
use crate::store::lock_guard::PackGuard;
use crate::store::recovery;
use crate::store::save;
use crate::verification::{rounds, stretch};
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
pub fn build_verification(session: &Session) -> Result<Option<rounds::Verification>, Reason> {
    let world = session.world();
    Ok(stretch::build_verification(
        session.root(),
        &world.pack_rev,
        world.state_rev,
        session.defs(),
    )?)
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
/// spookery_engine::peek(root).unwrap().play(&presence, "");
/// ```
pub fn peek(root: &Path) -> Result<Session<()>, Reason> {
    let _read = lock::take_read(root)?;
    Ok(open_tip(root)?)
}

/// The host text at the journal tip: effect rows from the journal, then the meter rows.
/// One read guard covers the session and the journal read, so both come from one save.
pub fn peek_digest(root: &Path) -> Result<String, Reason> {
    let _read = lock::take_read(root)?;
    build_digest(&open_tip(root)?)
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
    let session = open_tip(root)?;
    session.write_latest_checkpoint(guard)?;
    Ok(session)
}

/// Write a fresh dice seed into `save.yaml` when it has none and the journal is still empty,
/// so the first round, and replay from the base save, roll from it. A seed already there stays.
pub(crate) fn choose_seed(root: &Path, guard: &PackGuard) -> Result<(), divergence::Error> {
    let Some(mut file_save) = read_unseeded_save(root)? else {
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
) -> Result<game::Instance, divergence::Error> {
    restore_save(root, guard)?;
    let session = open_tip_unchecked(root)?;
    session.write_latest_checkpoint(guard)?;
    Ok(session.into_instance())
}

/// Put the latest checkpoint back in `save.yaml` when it should hold it and does not, as
/// `recovery::rebuild_lost_save` decides.
fn restore_save(root: &Path, guard: &PackGuard) -> Result<(), divergence::Error> {
    if let Some(bytes) = recovery::rebuild_lost_save(root)? {
        session::write_save_file(root, &bytes, guard)?;
    }
    Ok(())
}

/// The session on the pack's `save.yaml`, checked against the pack. A save that later journal
/// lines continue is a checkpoint, and resume checks the tip instead.
pub(crate) fn open(root: &Path) -> Result<Session<()>, divergence::Error> {
    if !root.join("pack.yaml").is_file() {
        return Err(Reason::NotInSpec.into());
    }
    let file = save_file::read(root)?.ok_or(Reason::NotInSpec)?;
    let defs = Arc::new(loader::run(root)?);
    let save = save_file::check(file, Some(&defs))?;
    Ok(Session::from_parts(root, save, defs)?)
}

/// The host's digest text for `session`: the effect rows of every round since the last line that
/// moved `pack_rev`, which the rules play again because a line keeps only the hash of what its
/// rounds showed, then its meter rows. When the pack files no longer hash to the tip's
/// `pack_rev`, or no round is past that line, it lists the meter rows only and plays nothing. When
/// a round plays differently from its line, it lists the meter rows only.
fn build_digest(session: &Session<()>) -> Result<String, Reason> {
    let root = session.root();
    let base = store::bundle::read_base(root)?;
    store::bundle::read_checked_lines(root, &base).map_err(|error| error.reason)?;
    let mut played = Vec::new();
    if loader::hash(root)? == session.world().pack_rev {
        let stretch = stretch::find(root, None, Some(&base)).map_err(Reason::from)?;
        let has_round = |lines: &[line::Line]| {
            (lines.iter())
                .any(|line| matches!(line, line::Line::Change(change) if !change.rounds.is_empty()))
        };
        if let Some(stretch) = stretch.filter(|stretch| has_round(&stretch.lines)) {
            let defs = Arc::clone(session.defs());
            let mut keep = |round: &line::Round| {
                let effects = round.effects.iter().cloned();
                played.extend(effects.map(|effect| (round.round_index, effect)));
            };
            if rounds::run_with(&stretch.lines, stretch.save, defs, &mut keep).is_err() {
                played.clear();
            }
        }
    }
    let effects: Vec<_> = (played.iter())
        .map(|(round_index, effect)| (*round_index, effect))
        .collect();
    Ok(session.render_effects_and_meters(&effects))
}

/// The journal tip in memory: the session on `save.yaml`, checked, with the open bundle's
/// lines past it put in, and the tip checked when any was. Writes nothing.
fn open_tip(root: &Path) -> Result<Session<()>, divergence::Error> {
    let (session, applied) = apply_open_lines(open(root)?)?;
    if applied {
        let has_round = store::bundle::has_round(root, session.world().round_index)?;
        save::reconciliation::check(session.defs(), session.world(), has_round)?;
    }
    Ok(session)
}

/// The save in `save.yaml` when it has no dice seed and the journal is still empty. `None` when
/// it has a seed, or the journal has a checkpoint or an open bundle.
fn read_unseeded_save(root: &Path) -> Result<Option<Save>, divergence::Error> {
    if store::bundle::refs::read_latest_checkpoint(root)?.is_some()
        || store::bundle::find_open(root).is_some()
    {
        return Ok(None);
    }
    let file_save = save::parse_bytes(&save::file::read_bytes(&root.join(save::FILE))?)?;
    Ok(file_save.seed.is_empty().then_some(file_save))
}

/// The journal tip in memory and unchecked: the session on `save.yaml`, which holds the latest
/// checkpoint, with the open bundle's lines past it put in.
fn open_tip_unchecked(root: &Path) -> Result<Session<()>, divergence::Error> {
    let bytes = save::file::read_bytes(&root.join(save::FILE))?;
    let defs = Arc::new(loader::run(root)?);
    let session = Session::from_parts(root, save::parse_bytes(&bytes)?, defs)?;
    Ok(apply_open_lines(session)?.0)
}

/// `session` with the rows of each line in the open bundle past its save put in. The second
/// value is whether any line was.
fn apply_open_lines(session: Session<()>) -> Result<(Session<()>, bool), divergence::Error> {
    let lines = store::bundle::read_open_lines(session.root())?;
    let root = session.root().to_path_buf();
    let (mut replayed_save, defs) = session.into_instance().into_parts();
    let base_rev = replayed_save.state_rev;
    let mut applied = false;
    for line in &lines {
        if line.state_rev_after() <= base_rev {
            continue;
        }
        replayed_save = line.apply(replayed_save)?;
        applied = true;
    }
    Ok((Session::from_parts(&root, replayed_save, defs)?, applied))
}
