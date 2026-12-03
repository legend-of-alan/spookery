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

#[cfg(test)]
mod tests {
    use crate::game::component;
    use crate::store::journal;
    use crate::store::records::Record;
    use crate::testing;

    #[test]
    fn a_migrate_line_reads_back_with_the_pack_rev_and_the_rows_the_migrate_changed() {
        let root = testing::copy_pack("docks", "migrate-line");
        testing::play_empty_round(&root);
        let stamina = "  - id: stamina\n    min: 0\n    base_cap: 10\n    max: 10\n    base: 6\n";
        testing::append(&root.join("rules/meters.yaml"), stamina);
        let before = testing::replay_world(&root);
        super::pack(&root).unwrap();

        let records = journal::read_records(&root).unwrap();
        let Some(Record::Change(line)) = records.last() else {
            panic!("the migrate wrote no change line: {records:?}");
        };
        assert!(line.rounds.is_empty(), "{line:?}");
        let state_revs = (line.state_rev_before, line.state_rev_after);
        assert_eq!(state_revs, (before.state_rev, before.state_rev + 1));
        let pack_rev = crate::loader::hash(&root).unwrap();
        assert_eq!(line.get_pack_rev(), Some(pack_rev.as_str()));
        let actors = before.reader().query::<&component::ControlType>();
        for (actor_id, _) in actors.iter() {
            let row = line.entries.get(&format!("meters.{actor_id}"));
            let added = row.and_then(|entries| entries.get("stamina"));
            let want = serde_json::json!({ "base": 6, "offset": 0 });
            assert_eq!(added, Some(&want), "{actor_id}: {:?}", line.entries);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
