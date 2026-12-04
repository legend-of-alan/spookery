//! Parse, emit and check the save.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_saphyr::SerializerOptions;

use crate::diagnostic::{self, diagnose_schema_tag, parse_file, Code, Diagnostic};
use crate::ecs;
use crate::entity;
use crate::format;
use crate::game::component::Meter;
use crate::game::{component, Save};
use crate::pack_defs::PackDefs;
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
        if format::check_rules_rev(probe.rules_rev).is_err() {
            return Err(vec![build_rules_rev_diagnostic(text)]);
        }
    }
    parse_file(FILE, text, false)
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

/// What the journal and the pack files say about a save, which `check_file` checks it
/// against.
pub(crate) struct JournalFacts {
    /// The hash of the pack files.
    pub(crate) pack_hash: Result<String, Reason>,
    /// The `pack_rev` at the journal tip: the newest line past the save that moved it, or the
    /// save's own.
    pub(crate) tip_pack_rev: String,
    /// A migrate line past the save follows it, so the migrate accepted any hand edit.
    pub(crate) has_later_migrate: bool,
    /// A line past the save follows it, so the save is a checkpoint and not the tip.
    pub(crate) has_later_line: Result<bool, format::JournalError>,
    /// The save claims the latest checkpoint's `state_rev` but not its bytes.
    pub(crate) is_edit_of_latest_checkpoint: Result<bool, format::JournalError>,
    /// The pack has played a round.
    pub(crate) has_round: Result<bool, format::JournalError>,
}

/// `Some` when the pack files are not the journal tip's hash.
fn find_rev_mismatch(facts: &JournalFacts, bytes: &[u8]) -> Option<Diagnostic> {
    match &facts.pack_hash {
        Ok(pack_hash) if facts.tip_pack_rev != *pack_hash => {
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

/// Parses a save from its bytes, or gives every diagnostic for them. Bytes that are not UTF-8 are
/// `SCHEMA`.
pub(crate) fn parse_bytes(bytes: &[u8]) -> Result<Save, Vec<Diagnostic>> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        vec![
            Diagnostic::schema_error(FILE, "this file is not UTF-8 text", "save it as UTF-8")
                .at_key_path("schema"),
        ]
    })?;
    parse(text)
}

/// Checks `save` against its file `bytes`, `defs` and `facts`, and gives it back, or every
/// diagnostic for it. A hand edit is refused unless a later migrate line accepted it. A checkpoint
/// save is not the tip, so only a save that no line continues is checked against `defs`, through
/// `check::run`. `check::run` checks a world against the pack alone, and this checks the file.
pub(crate) fn check_file(
    mut save: Save,
    bytes: &[u8],
    defs: Option<&PackDefs>,
    facts: JournalFacts,
) -> Result<Save, Vec<Diagnostic>> {
    let mut diagnostics = diagnose_text(&save, bytes);
    if let Some(diagnostic) = find_rev_mismatch(&facts, bytes) {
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
                    FILE,
                    Reason::HandEdit,
                    "this save differs from the latest checkpoint it claims",
                    "restore the file, or run spook migrate to keep the edit if no round follows it",
                )
                .at_key_path("save"),
            ),
            Err(err) => {
                let ref_file = format::refs::LATEST_CHECKPOINT_REF_FILE;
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
