//! Migrate a pack: bring the save at the journal tip to the pack's current files, as one change
//! line.

use std::path::Path;
use std::sync::Arc;

use crate::diagnostic;
use crate::game::{self, Save};
use crate::loader;
use crate::replay::{self, verification};
use crate::rules::spawn;
use crate::startup;
use crate::store::journal::{self, refs};
use crate::store::lock::{self, PackGuard};
use crate::store::records::{self, ChangeRecord};
use crate::store::{self, rows, save};
use crate::Reason;

/// What a migrate reports: the rounds no verification can play again.
#[derive(Debug)]
pub struct Report {
    /// The first and last round past the last verification that no verification can play again,
    /// because they ran under a pack the files no longer hash to.
    pub unverified_rounds: Option<(u64, u64)>,
}

/// What a migrate starts from: the save at the journal tip before it, the instance it changes, and
/// the save bytes to put back in `save.yaml` after it.
struct Source {
    save_before: Save,
    instance: game::Instance,
    restored_save: Option<Vec<u8>>,
}

/// Migrate the journal tip and commit one change line with the rows the migrate changed. A hand
/// edit of the latest checkpoint is migrated as it stands, and before round 1 the starting save
/// is built again from the pack.
pub fn pack(pack: &Path) -> Result<Report, Reason> {
    let guard = lock::take(pack)?;
    startup::choose_seed(pack, &guard)?;
    let Source {
        save_before,
        mut instance,
        restored_save,
    } = load_source(pack, &guard)?;
    let pack_rev = loader::hash(pack)?;
    let (defs, mut world) = instance.split_mut();
    world.bump_state_rev()?;
    save::migration::run(defs, &mut world, pack_rev.clone())?;
    let has_round = journal::has_round(pack, world.round_index).map_err(|error| error.reason)?;
    save::check::run(defs, &world, has_round)
        .map_err(|diagnostics| diagnostic::find_reason(&diagnostics))?;
    let (rows, entries) = rows::diff(&save_before, &world)?;
    let record = ChangeRecord {
        state_rev_before: save_before.state_rev,
        state_rev_after: world.state_rev,
        rows,
        entries,
        ..ChangeRecord::default()
    };
    store::commit_migrate(pack, &world, record, restored_save.as_deref(), &guard)?;
    let records = journal::read_records(pack).map_err(|error| error.reason)?;
    let unverified_rounds = verification::read_unverified_rounds(pack, &records)?;
    Ok(Report { unverified_rounds })
}

/// The source to migrate, at the journal tip. A hand edit of the latest checkpoint is migrated from
/// that checkpoint to the edit, and one with rounds in the open bundle past it is refused, because
/// the tip does not hold it.
fn load_source(pack: &Path, guard: &PackGuard) -> Result<Source, replay::Error> {
    let bytes = journal::read_save(&pack.join(save::FILE))?;
    let file_save = save::parse_bytes(&bytes)?;
    let is_hand_edit = refs::is_edit_of_latest_checkpoint(pack, file_save.state_rev, &bytes)?;
    let has_later_record = journal::read_open_records(pack)?.iter().any(|record| {
        !matches!(record, records::Record::Checkpoint(_))
            && record.state_rev_after() > file_save.state_rev
    });
    let (before_bytes, instance, restored_save) = match (has_later_record, is_hand_edit) {
        (true, true) => return Err(Reason::HandEdit.into()),
        (true, false) => {
            let instance = startup::load_tip_unchecked(pack, guard)?;
            (save::emit(instance.world())?.into_bytes(), instance, None)
        }
        (false, true) => {
            let checkpoint_path = journal::build_checkpoint_path(pack, file_save.state_rev);
            let checkpoint_bytes = journal::read_save(&checkpoint_path)?;
            let defs = Arc::new(loader::run(pack)?);
            let instance = game::Instance::new(file_save, defs);
            (checkpoint_bytes.clone(), instance, Some(checkpoint_bytes))
        }
        (false, false) => {
            let defs = Arc::new(loader::run(pack)?);
            (bytes, game::Instance::new(file_save, defs), None)
        }
    };
    let instance = if journal::has_round(pack, instance.world().round_index)? {
        instance
    } else {
        build_starting_instance(&instance)?
    };
    Ok(Source {
        save_before: save::parse_bytes(&before_bytes)?,
        instance,
        restored_save,
    })
}

/// `instance`'s starting save, spawned from its defs. Only the header is kept.
fn build_starting_instance(instance: &game::Instance) -> Result<game::Instance, Reason> {
    let empty_save = instance.world().copy_header();
    let mut instance = game::Instance::new(empty_save, Arc::clone(instance.defs()));
    let (defs, mut world) = instance.split_mut();
    spawn::run(defs, &mut world, &defs.list_entity_def_ids())?;
    Ok(instance)
}
