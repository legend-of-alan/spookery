//! The pack's `save.yaml` with what the journal and the pack files say about it, and the check of
//! the file against them.

use std::path::Path;

use crate::diagnostic::{self, Code, Diagnostic};
use crate::game::ecs;
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::loader;
use crate::storage::bundle;
use crate::storage::journal::{self, line};
use crate::storage::save::{self, reconciliation};
use crate::Reason;

/// The pack's `save.yaml`: its bytes, the save they hold, and what the journal and the pack files
/// say about that save.
pub(crate) struct SaveFile {
    pub(crate) bytes: Vec<u8>,
    pub(crate) save: Save,
    pub(crate) facts: JournalFacts,
}

/// What the journal and the pack files say about a save, which `check` checks it against.
pub(crate) struct JournalFacts {
    /// The hash of the pack files.
    pub(crate) pack_hash: Result<String, Reason>,
    /// The `pack_rev` at the journal tip: the newest line past the save that moved it, or the
    /// save's own.
    pub(crate) tip_pack_rev: String,
    /// A migrate line past the save follows it, so the migrate accepted any hand edit.
    pub(crate) has_later_migrate: bool,
    /// A line past the save follows it, so the save is a checkpoint and not the tip.
    pub(crate) has_later_line: Result<bool, journal::Error>,
    /// The save claims the latest checkpoint's `state_rev` but not its bytes.
    pub(crate) is_edit_of_latest_checkpoint: Result<bool, journal::Error>,
    /// The pack has committed a round.
    pub(crate) has_round: Result<bool, journal::Error>,
}

/// Read the pack's `save.yaml` and the facts `check` checks it against. `None` when the pack has
/// no save.
pub(crate) fn read(pack: &Path) -> Result<Option<SaveFile>, Vec<Diagnostic>> {
    let Some(save::file::Contents { bytes, save }) = save::file::read(pack)? else {
        return Ok(None);
    };
    let open_lines = bundle::read_open_lines(pack);
    let later_lines: Vec<&line::Change> = (open_lines.as_deref().unwrap_or_default().iter())
        .filter(|line| line.state_rev_after() > save.state_rev)
        .filter_map(|line| match line {
            line::Line::Change(change) => Some(change),
            line::Line::Checkpoint(_) => None,
        })
        .collect();
    let tip_pack_rev = (later_lines.iter().rev())
        .find_map(|change| change.get_pack_rev())
        .unwrap_or(&save.pack_rev)
        .to_string();
    let has_later_migrate = later_lines.iter().any(|change| change.rounds.is_empty());
    let has_later_line = !later_lines.is_empty();
    let facts = JournalFacts {
        pack_hash: loader::hash(pack),
        tip_pack_rev,
        has_later_migrate,
        has_later_line: open_lines.map(|_| has_later_line),
        is_edit_of_latest_checkpoint: bundle::refs::is_edit_of_latest_checkpoint(
            pack,
            save.state_rev,
            &bytes,
        ),
        has_round: bundle::has_round(pack, save.round_index),
    };
    Ok(Some(SaveFile { bytes, save, facts }))
}

/// Checks `file` against `defs` and its facts, and gives its save back, or every diagnostic for
/// it. A hand edit is refused unless a later migrate line accepted it. A checkpoint save is not
/// the tip, so only a save that no line continues is checked against `defs`, through
/// `reconciliation::check`, which checks a world against the pack alone.
pub(crate) fn check(file: SaveFile, defs: Option<&PackDefs>) -> Result<Save, Vec<Diagnostic>> {
    let SaveFile {
        bytes,
        mut save,
        facts,
    } = file;
    let mut diagnostics = save::diagnose_text(&save, &bytes);
    if let Some(diagnostic) = find_rev_mismatch(&facts, &bytes) {
        diagnostics.insert(0, diagnostic);
    }
    let is_hand_edit = |diagnostic: &Diagnostic| diagnostic.code == Code::Error(Reason::HandEdit);
    if facts.has_later_migrate {
        diagnostics.retain(|diagnostic| !is_hand_edit(diagnostic));
    } else if !diagnostics.iter().any(is_hand_edit) {
        match facts.is_edit_of_latest_checkpoint {
            Ok(false) => {}
            Ok(true) => diagnostics.push(
                Diagnostic::error(
                    save::FILE,
                    Reason::HandEdit,
                    "this save differs from the latest checkpoint it claims",
                    "restore the file, or run spook migrate to keep the edit if no round follows it",
                )
                .at_key_path("save"),
            ),
            Err(err) => {
                let ref_file = journal::refs::LATEST_CHECKPOINT_FILE;
                let hint = format!("check that {ref_file} is readable");
                let message = "the latest checkpoint could not be read";
                let diagnostic = Diagnostic::error(ref_file, err.reason, message, &hint);
                diagnostics.push(diagnostic.at_key_path("schema"));
            }
        }
    }
    if let Some(defs) = defs.filter(|_| !matches!(facts.has_later_line, Ok(true))) {
        let world = ecs::World::new(save);
        let has_round = facts.has_round.unwrap_or_else(|err| {
            let is_reported = |diagnostic: &Diagnostic| diagnostic.code == Code::Error(err.reason);
            if !diagnostics.iter().any(is_reported) {
                let hint = "run spook verify to find what is damaged";
                diagnostics.push(Diagnostic::error(
                    &err.file_path,
                    err.reason,
                    &err.detail,
                    hint,
                ));
            }
            true
        });
        if let Err(more) = reconciliation::check(defs, &world, has_round) {
            diagnostics.extend(more);
        }
        save = world.into_inner();
    }
    if diagnostics.is_empty() {
        Ok(save)
    } else {
        Err(diagnostics)
    }
}

/// `Some` when the pack files are not the journal tip's hash.
fn find_rev_mismatch(facts: &JournalFacts, bytes: &[u8]) -> Option<Diagnostic> {
    match &facts.pack_hash {
        Ok(pack_hash) if facts.tip_pack_rev != *pack_hash => {
            let mut diagnostic = Diagnostic::error(
                save::FILE,
                Reason::PackRevMismatch,
                "pack_rev does not match the pack hash",
                "run spook migrate to bring the save to the pack files",
            )
            .at_key_path("pack_rev");
            if let Ok(text) = std::str::from_utf8(bytes) {
                diagnostic =
                    diagnostic.at_file_location(diagnostic::find_nth(text, "pack_rev:", 0));
            }
            Some(diagnostic)
        }
        Ok(_) => None,
        Err(_) => Some(
            Diagnostic::error(
                save::FILE,
                Reason::Schema,
                "the pack files could not be hashed",
                "check that the pack files are readable",
            )
            .at_key_path("pack_rev"),
        ),
    }
}
