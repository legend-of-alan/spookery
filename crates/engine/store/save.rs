//! Load, read and write the save.

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;
use serde_saphyr::SerializerOptions;

use crate::diagnostic::{self, diagnose_schema_tag, parse_file, Code, Diagnostic};
use crate::ecs;
use crate::entity;
use crate::game::component::Meter;
use crate::game::{component, Save};
use crate::loader;
use crate::pack_defs::PackDefs;
use crate::store;
use crate::store::journal::{self, refs};
use crate::store::records;
use crate::Reason;

pub(crate) mod check;
pub(crate) mod migration;

pub(crate) const FILE: &str = "state/save.yaml";

fn build_emit_options() -> SerializerOptions {
    serde_saphyr::ser_options! {
        indent_step: 2,
        compact_list_indent: false,
        anchor_generator: None,
        min_fold_chars: usize::MAX,
        folded_wrap_chars: usize::MAX,
        tagged_enums: false,
        prefer_block_scalars: false,
        quote_all: false,
        yaml_12: false,
    }
}

/// Reads a save. A save from older rules, even one with a field these rules dropped, such as
/// `presence`, is refused as `RULES_REV_MISMATCH`.
pub fn parse(text: &str) -> Result<Save, Vec<Diagnostic>> {
    if let Some(diagnostic) = diagnose_schema_tag(text, crate::diagnostic::SAVE_SCHEMA, FILE) {
        return Err(vec![diagnostic]);
    }
    #[derive(Deserialize)]
    struct RulesProbe {
        #[serde(default)]
        rules_rev: u64,
    }
    if let Ok(probe) = serde_saphyr::from_str::<RulesProbe>(text) {
        if store::check_rules_rev(probe.rules_rev).is_err() {
            return Err(vec![build_rules_rev_diagnostic(text)]);
        }
    }
    parse_file(FILE, text, false)
}

/// Parses a save from its bytes. Bytes that are not UTF-8 are `SCHEMA`.
pub(crate) fn parse_bytes(bytes: &[u8]) -> Result<Save, Reason> {
    let text = std::str::from_utf8(bytes).map_err(|_| Reason::Schema)?;
    parse(text).map_err(|diagnostics| diagnostic::find_reason(&diagnostics))
}

pub fn emit(save: &Save) -> Result<String, Reason> {
    let text = serde_saphyr::to_string_with_options(save, build_emit_options())
        .map_err(|_| Reason::Schema)?;
    Ok(ensure_trailing_lf(text))
}

fn build_rules_rev_diagnostic(text: &str) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(
        FILE,
        Reason::RulesRevMismatch,
        "this save was written by different rules",
        "start a fresh save",
    )
    .at_key_path("rules_rev");
    diagnostic = diagnostic.at_file_location(diagnostic::find_nth(text, "rules_rev:", 0));
    diagnostic
}

fn ensure_trailing_lf(mut text: String) -> String {
    while text.ends_with('\n') {
        text.pop();
    }
    text.push('\n');
    text
}

/// Every meter the save lists, with the entity that holds it.
fn list_saved_meters(
    world: &ecs::World<Save>,
) -> impl Iterator<Item = (&entity::Id, &str, &Meter)> {
    let meters = world.reader().query::<&Meter>();
    (meters.iter()).flat_map(|(_, meters)| meters.iter_with_id())
}

/// Every flag id the save lists, on any entity.
pub(crate) fn list_saved_flag_ids(world: &ecs::World<Save>) -> BTreeSet<&str> {
    let flags = world.reader().query::<&component::Flag>();
    let flag_ids = (flags.iter()).flat_map(|(_, flags)| flags.iter());
    flag_ids.map(|(flag_id, ())| flag_id).collect()
}

/// The `pack_rev` of the newest line in `live` past the checkpoint that moved it, or the save's
/// own.
fn find_tip_pack_rev<'rec>(live: &'rec [records::Record], save: &'rec Save) -> &'rec str {
    live.iter()
        .rev()
        .filter(|entry| entry.state_rev_after() > save.state_rev)
        .find_map(|entry| match entry {
            records::Record::Change(record) => record.get_pack_rev(),
            records::Record::Checkpoint(_) => None,
        })
        .unwrap_or(&save.pack_rev)
}

/// `Some` when the pack files are not the journal tip's hash.
fn find_rev_mismatch(root: &Path, tip_pack_rev: &str, bytes: &[u8]) -> Option<Diagnostic> {
    match loader::hash(root) {
        Ok(rev) if tip_pack_rev != rev => {
            let mut diagnostic = Diagnostic::error(
                FILE,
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
                FILE,
                Reason::Schema,
                "the pack files could not be hashed",
                "check that the pack files are readable",
            )
            .at_key_path("pack_rev"),
        ),
    }
}

/// The on-disk save is a checkpoint. Later records in the open bundle still have to be replayed.
fn has_later_records(live: &[records::Record], save: &Save) -> bool {
    live.iter().any(|entry| match entry {
        records::Record::Checkpoint(_) => false,
        _ => entry.state_rev_after() > save.state_rev,
    })
}

/// The save in `bytes`, or every diagnostic for it. A hand edit is refused unless a later
/// migrate record accepted it. A checkpoint save is not the tip, so only a save that no
/// record continues is checked against `defs`.
pub(crate) fn load(
    root: &Path,
    defs: Option<&PackDefs>,
    bytes: &[u8],
) -> Result<Save, Vec<Diagnostic>> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        vec![
            Diagnostic::schema_error(FILE, "this file is not UTF-8 text", "save it as UTF-8")
                .at_key_path("schema"),
        ]
    })?;
    let mut save = parse(text)?;
    let live = journal::read_open_records(root).unwrap_or_default();
    let mut diagnostics = diagnose_text(&save, bytes);
    if let Some(diagnostic) = find_rev_mismatch(root, find_tip_pack_rev(&live, &save), bytes) {
        diagnostics.insert(0, diagnostic);
    }
    let migrate_follows = live.iter().any(|entry| match entry {
        records::Record::Change(record) => {
            record.rounds.is_empty() && record.state_rev_after > save.state_rev
        }
        records::Record::Checkpoint(_) => false,
    });
    let has_later = has_later_records(&live, &save);
    let is_hand_edit = |diagnostic: &Diagnostic| diagnostic.code == Code::Error(Reason::HandEdit);
    if migrate_follows {
        diagnostics.retain(|diagnostic| !is_hand_edit(diagnostic));
    } else if !diagnostics.iter().any(is_hand_edit) {
        match refs::is_edit_of_latest_checkpoint(root, save.state_rev, bytes) {
            Ok(false) => {}
            Ok(true) => diagnostics.push(
                Diagnostic::error(
                    FILE,
                    Reason::HandEdit,
                    "this save differs from the latest checkpoint it claims",
                    "restore the file, or run spook migrate to keep the edit if no round follows it",
                )
                .at_key_path("save"),
            ),
            Err(err) => diagnostics.push(
                Diagnostic::error(
                    refs::LATEST_CHECKPOINT_REF,
                    err.reason,
                    "the latest checkpoint could not be read",
                    &format!("check that {} is readable", refs::LATEST_CHECKPOINT_REF),
                )
                .at_key_path("schema"),
            ),
        }
    }
    if let Some(defs) = defs.filter(|_| !has_later) {
        let world = ecs::World::new(save);
        let has_round = journal::has_round(root, world.round_index).unwrap_or_else(|err| {
            let is_reported = |diagnostic: &Diagnostic| diagnostic.code == Code::Error(err.reason);
            if !diagnostics.iter().any(is_reported) {
                let hint = "run spook verify to find what is damaged";
                diagnostics.push(Diagnostic::error(&err.file, err.reason, &err.detail, hint));
            }
            true
        });
        if let Err(more) = check::run(defs, &world, has_round) {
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

/// A save that is not its own canonical text.
fn diagnose_text(save: &Save, bytes: &[u8]) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    match emit(save) {
        Ok(emitted) if emitted.as_bytes() != bytes => {
            let line = std::str::from_utf8(bytes).ok().and_then(|live| {
                find_first_diverged_line(live, &emitted).map(|(line_no, _)| line_no)
            });
            let mut diagnostic = Diagnostic::error(
                FILE,
                Reason::HandEdit,
                "this save does not match the canonical text",
                "run spook migrate to keep the edit, or restore the file",
            );
            diagnostic = match line {
                Some(line) => diagnostic.at_line(line, None),
                None => diagnostic.at_key_path("save"),
            };
            diagnostics.push(diagnostic);
        }
        Ok(_) => {}
        Err(_) => diagnostics.push(
            Diagnostic::error(
                FILE,
                Reason::Schema,
                "the save could not be written back as YAML",
                "fix the values so they match the save format",
            )
            .at_key_path("save"),
        ),
    }
    diagnostics
}

/// First 1-based line number and line text from `live` that differs from `expected`.
pub(crate) fn find_first_diverged_line(live: &str, expected: &str) -> Option<(u32, String)> {
    for (index, (left, right)) in live.lines().zip(expected.lines()).enumerate() {
        if left != right {
            return Some(((index + 1) as u32, left.to_string()));
        }
    }
    let live_count = live.lines().count();
    let expected_count = expected.lines().count();
    if live_count != expected_count {
        let number = live_count.min(expected_count) + 1;
        let line = live
            .lines()
            .nth(number - 1)
            .or_else(|| expected.lines().nth(number - 1))
            .unwrap_or("")
            .to_string();
        return Some((number as u32, line));
    }
    if live.as_bytes() != expected.as_bytes() {
        return Some((1, live.lines().next().unwrap_or("").to_string()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn docks_save_round_trips_through_emitter() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/packs/docks/state/save.yaml");
        let original = fs::read_to_string(&path).unwrap();
        let empty = "flags: {}
";
        let with_flags = "flags:
  mira:
    - wary
  \"place:docks_shop\":
    - lit
  \"path:docks_shop.stairs\":
    - open
  \"story:tale\":
    - told
  world:
    - gate_locked
    - rang
";
        assert!(original.contains(empty));
        for text in [original.clone(), original.replace(empty, with_flags)] {
            let save = parse(&text).unwrap();
            let emitted = emit(&save).unwrap();
            assert_eq!(emitted, text);
        }
    }
}
