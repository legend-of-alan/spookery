//! Migrate a pack: bring the save at the journal tip to the pack's current files.

use std::path::Path;
use std::sync::Arc;

use crate::game;
use crate::loader;
use crate::replay;
use crate::rules::spawn;
use crate::startup;
use crate::store::journal;
use crate::store::lock::{self, PackGuard};
use crate::store::records;
use crate::store::save;
use crate::Reason;

/// Migrate the journal tip. A save that the journal has not passed is migrated as it stands, and
/// before round 1 the starting save is built again from the pack.
pub fn migrate_pack(pack: &Path) -> Result<(), Reason> {
    let guard = lock::take(pack)?;
    startup::choose_seed(pack, &guard)?;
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
    let file_save = save::parse_bytes(&bytes)?;
    let is_hand_edit = journal::is_edit_of_latest_checkpoint(pack, file_save.state_rev, &bytes)?;
    let has_later_record = journal::read_live_records(pack)?.iter().any(|record| {
        !matches!(record, records::Record::Checkpoint(_))
            && record.state_rev_after() > file_save.state_rev
    });
    let instance = match (has_later_record, is_hand_edit) {
        (true, true) => return Err(Reason::HandEdit.into()),
        (true, false) => startup::load_tip_unchecked(pack, guard)?,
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
