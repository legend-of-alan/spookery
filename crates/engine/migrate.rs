//! Migrate a pack: bring the save at the journal tip to the pack's current files, as one change
//! line.

pub(crate) mod migration;

use std::path::Path;
use std::sync::Arc;

use crate::diagnostic;
use crate::game::{self, Save};
use crate::loader;
use crate::rules::spawn;
use crate::session;
use crate::startup::{self, save_file};
use crate::storage::bundle;
use crate::storage::journal::divergence;
use crate::storage::journal::line;
use crate::storage::lock;
use crate::storage::lock_guard::PackGuard;
use crate::storage::save::{self, diff};
use crate::verification;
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
    startup::restore_save(pack, &guard)?;
    let Source {
        save_before,
        mut instance,
        restored_save,
    } = load_source(pack, &guard)?;
    let pack_rev = loader::hash(pack)?;
    let (defs, mut world) = instance.split_mut();
    world.bump_state_rev()?;
    migration::run(defs, &mut world, pack_rev.clone())?;
    let has_round = bundle::has_round(pack, world.round_index).map_err(|error| error.reason)?;
    save::reconciliation::check(defs, &world, has_round)
        .map_err(|diagnostics| diagnostic::find_reason(&diagnostics))?;
    let diff = diff::compare(&save_before, &world)?;
    let change = line::Change {
        state_rev_before: save_before.state_rev,
        state_rev_after: world.state_rev,
        diff,
        ..line::Change::default()
    };
    session::commit_migrate(pack, &world, change, restored_save.as_deref(), &guard)?;
    let lines = bundle::read_lines(pack).map_err(|error| error.reason)?;
    let base = bundle::read_base(pack)?;
    let unverified_rounds = verification::journal::read_unverified_rounds(pack, &lines, &base)?;
    Ok(Report { unverified_rounds })
}

/// The source to migrate, at the journal tip. A hand edit of the latest checkpoint is migrated from
/// that checkpoint to the edit, and one with rounds in the open bundle past it is refused, because
/// the tip does not hold it.
fn load_source(pack: &Path, guard: &PackGuard) -> Result<Source, divergence::Error> {
    let save_file::SaveFile {
        bytes,
        save: file_save,
        facts,
    } = save_file::read(pack)?.ok_or(Reason::NotInSpec)?;
    let is_hand_edit = facts.is_edit_of_latest_checkpoint?;
    let has_later_line = facts.has_later_line?;
    let (before_bytes, instance, restored_save) = match (has_later_line, is_hand_edit) {
        (true, true) => return Err(Reason::HandEdit.into()),
        (true, false) => {
            let instance = startup::load_tip_unchecked(pack, guard)?;
            (save::emit(instance.world())?.into_bytes(), instance, None)
        }
        (false, true) => {
            let checkpoint_path = bundle::build_checkpoint_path(pack, file_save.state_rev);
            let checkpoint_bytes = save::file::read_bytes(&checkpoint_path)?;
            let defs = Arc::new(loader::run(pack)?);
            let instance = game::Instance::new(file_save, defs);
            (checkpoint_bytes.clone(), instance, Some(checkpoint_bytes))
        }
        (false, false) => {
            let defs = Arc::new(loader::run(pack)?);
            (bytes, game::Instance::new(file_save, defs), None)
        }
    };
    let instance = if bundle::has_round(pack, instance.world().round_index)? {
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
