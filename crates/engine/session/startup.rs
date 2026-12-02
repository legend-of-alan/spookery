//! Turn a pack directory into a session at the journal tip, and migrate it.

use std::path::Path;
use std::sync::Arc;

use super::Session;
use crate::game;
use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::replay;
use crate::rules::spawn;
use crate::store::durability::write_atomic;
use crate::store::journal;
use crate::store::lock::{self, PackGuard};
use crate::store::records;
use crate::store::save;
use crate::Reason;

/// Open the pack at the journal tip. `save.yaml` stays the last checkpoint.
/// Records after that checkpoint are in the live bundle, so closed bundles stay unread.
/// The caller holds the pack lock, so a crash is repaired and the checkpoint committed.
pub(crate) fn load_tip(pack: &Path, guard: &PackGuard) -> Result<Session<()>, Reason> {
    choose_seed(pack, guard)?;
    rebuild_save(pack, guard)?;
    let session = peek_tip(pack)?;
    let write_guard = lock::take_write(pack, guard)?;
    crate::store::write_latest_checkpoint(pack, session.world(), &write_guard)?;
    Ok(session)
}

/// Write a fresh dice seed into `save.yaml` when it has none and the journal is still empty,
/// so the first round, and replay from the base save, roll from it. A seed already there stays.
fn choose_seed(pack: &Path, guard: &PackGuard) -> Result<(), replay::Error> {
    if journal::read_latest_checkpoint_ref(pack)?.is_some()
        || journal::find_live_bundle(pack).is_some()
    {
        return Ok(());
    }
    let save_path = pack.join(save::FILE);
    let mut file_save = replay::parse_save_bytes(&journal::read_save(&save_path)?)?;
    if !file_save.seed.is_empty() {
        return Ok(());
    }
    file_save.seed = uuid::Uuid::new_v4().simple().to_string();
    let _write = lock::take_write(pack, guard)?;
    let text = save::emit(&file_save)?;
    Ok(write_atomic(&save_path, text.as_bytes())?)
}

/// The journal tip in memory. Writes nothing.
pub(crate) fn peek_tip(pack: &Path) -> Result<Session<()>, replay::Error> {
    let mut session = Session::open(pack)?;
    if replay_live_records(&mut session)? {
        let has_round = journal::has_round(pack, session.world().round_index)?;
        save::check::run(session.defs(), session.world(), has_round)?;
    }
    Ok(session)
}

/// Migrate the journal tip. A save that the journal has not passed is migrated as it stands, and
/// before round 1 the starting save is built again from the pack.
pub fn migrate_pack(pack: &Path) -> Result<(), Reason> {
    let guard = lock::take(pack)?;
    choose_seed(pack, &guard)?;
    let (mut instance, restarts_replay) = load_instance_to_migrate(pack, &guard)?;
    let (defs, mut world) = instance.split_mut();
    crate::store::commit_migrate(pack, defs, &mut world, restarts_replay, &guard)?;
    Ok(())
}

/// The instance to migrate, and whether replay must restart from it: it is a hand edit of the
/// latest checkpoint, or the starting save spawned again. A hand edit with live rounds past it is
/// refused, because the tip does not hold it.
fn load_instance_to_migrate(
    pack: &Path,
    guard: &PackGuard,
) -> Result<(game::Instance, bool), replay::Error> {
    let bytes = journal::read_save(&pack.join(save::FILE))?;
    let file_save = replay::parse_save_bytes(&bytes)?;
    let is_hand_edit = journal::is_edit_of_latest_checkpoint(pack, file_save.state_rev, &bytes)?;
    let has_later_record = journal::read_live_records(pack)?.iter().any(|record| {
        !matches!(record, records::Record::Checkpoint(_))
            && record.state_rev_after() > file_save.state_rev
    });
    let instance = match (has_later_record, is_hand_edit) {
        (true, true) => return Err(Reason::HandEdit.into()),
        (true, false) => load_tip_unchecked(pack, guard)?.instance,
        (false, _) => game::Instance::new(file_save, Arc::new(loader::run(pack)?)),
    };
    if journal::has_round(pack, instance.world().round_index)? {
        return Ok((instance, is_hand_edit));
    }
    Ok((build_starting_instance(&instance)?, true))
}

/// `instance`'s starting save, spawned from its defs. Only the header is kept.
fn build_starting_instance(instance: &game::Instance) -> Result<game::Instance, Reason> {
    let empty_save = instance.world().copy_header();
    let mut instance = game::Instance::new(empty_save, Arc::clone(instance.defs()));
    let (defs, mut world) = instance.split_mut();
    spawn::run(defs, &mut world, &defs.list_entity_def_ids())?;
    Ok(instance)
}

/// The journal tip in memory and unchecked. Migrate checks it after its changes.
fn load_tip_unchecked(pack: &Path, guard: &PackGuard) -> Result<Session<()>, replay::Error> {
    rebuild_save(pack, guard)?;
    let bytes = journal::read_save(&pack.join(save::FILE))?;
    let mut session = replay::open_at(pack, &bytes)?;
    replay_live_records(&mut session)?;
    let write_guard = lock::take_write(pack, guard)?;
    crate::store::write_latest_checkpoint(pack, session.world(), &write_guard)?;
    Ok(session)
}

/// Replay the live records past the save. `true` when any record was replayed.
fn replay_live_records(session: &mut Session<()>) -> Result<bool, replay::Error> {
    let entries = journal::read_live_records(session.root())?;
    let base_rev = session.world().state_rev;
    let mut replayed = false;
    for record in &entries {
        if record.state_rev_after() <= base_rev {
            continue;
        }
        replay::apply_record(session, record)?;
        replayed = true;
    }
    Ok(replayed)
}

fn rebuild_save(pack: &Path, guard: &PackGuard) -> Result<(), replay::Error> {
    let Some(latest) = journal::read_latest_checkpoint_ref(pack)? else {
        return Ok(());
    };
    let save_path = pack.join(save::FILE);
    match journal::read_save(&save_path) {
        Ok(bytes) => {
            if compute_blake2s_tagged(&bytes) == latest.state_hash {
                return Ok(());
            }
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if let Ok(file_save) = save::parse(text) {
                    if file_save.state_rev == latest.state_rev
                        || save::emit(&file_save)
                            .map(|emitted| emitted.into_bytes())
                            .ok()
                            .as_deref()
                            != Some(bytes.as_slice())
                    {
                        return Ok(());
                    }
                }
            }
        }
        Err(Reason::NotInSpec) => {}
        Err(reason) => return Err(reason.into()),
    }
    let entries = journal::read_records(pack)?;
    let report = replay::apply_journal(pack, &entries, None, Some(latest.state_rev))?;
    if compute_blake2s_tagged(&report.now_yaml) != latest.state_hash {
        return Err(replay::build_checkpoint_divergence(
            latest.state_rev,
            latest.round_index,
            "state hash differed",
        )
        .with_replayed_bytes(report.now_yaml)
        .into());
    }
    let _write = lock::take_write(pack, guard)?;
    Ok(write_atomic(&save_path, &report.now_yaml)?)
}
