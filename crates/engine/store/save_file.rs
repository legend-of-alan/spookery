//! Read the pack's `save.yaml` with what the journal and the pack files say about it.

use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::format::records::{self, ChangeRecord};
use crate::format::save;
use crate::game::Save;
use crate::loader;
use crate::store::journal::{self, refs};
use crate::Reason;

/// The pack's `save.yaml`: its bytes, the save they hold, and what the journal and the pack files
/// say about that save.
pub(crate) struct SaveFile {
    pub(crate) bytes: Vec<u8>,
    pub(crate) save: Save,
    pub(crate) facts: save::JournalFacts,
}

/// Read the pack's `save.yaml` and the facts `save::check_file` checks it against. `None` when
/// the pack has no save.
pub(crate) fn read(pack: &Path) -> Result<Option<SaveFile>, Vec<Diagnostic>> {
    let bytes = match journal::read_save(&pack.join(save::FILE)) {
        Ok(bytes) => bytes,
        Err(Reason::NotInSpec) => return Ok(None),
        Err(reason) => {
            let detail = "state/save.yaml could not be read";
            let hint = "check that the file is readable";
            return Err(vec![
                Diagnostic::error(save::FILE, reason, detail, hint).at_key_path("schema")
            ]);
        }
    };
    let save = save::parse_bytes(&bytes)?;
    let open_records = journal::read_open_records(pack);
    let open_lines = open_records.as_deref().unwrap_or_default();
    let later_lines: Vec<&ChangeRecord> = (open_lines.iter())
        .filter(|record| record.state_rev_after() > save.state_rev)
        .filter_map(|record| match record {
            records::Record::Change(line) => Some(line),
            records::Record::Checkpoint(_) => None,
        })
        .collect();
    let tip_pack_rev = (later_lines.iter().rev())
        .find_map(|line| line.get_pack_rev())
        .unwrap_or(&save.pack_rev)
        .to_string();
    let has_later_migrate = later_lines.iter().any(|line| line.rounds.is_empty());
    let has_later_line = !later_lines.is_empty();
    let facts = save::JournalFacts {
        pack_hash: loader::hash(pack),
        tip_pack_rev,
        has_later_migrate,
        has_later_line: open_records.map(|_| has_later_line),
        is_edit_of_latest_checkpoint: refs::is_edit_of_latest_checkpoint(
            pack,
            save.state_rev,
            &bytes,
        ),
        has_round: journal::has_round(pack, save.round_index),
    };
    Ok(Some(SaveFile { bytes, save, facts }))
}
