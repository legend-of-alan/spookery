//! `world/world.yaml`: what the world itself starts with.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::loader::refusal::{Diagnostics, FileText};
use crate::loader::rule_list::compile;
use crate::loader::rule_list::parse::NoteYaml;
use crate::pack_defs;

/// The one pack file that says what the world starts with.
pub(super) const FILE: &str = "world/world.yaml";
const SCHEMA: &str = "world";

pub(super) fn load(text: &str) -> Result<pack_defs::world::Def, Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged(FILE, text, SCHEMA, false)?;
    let file_text = FileText { file: FILE, text };
    let mut diagnostics = Diagnostics::default();
    let mut notes = BTreeMap::new();
    for (index, note) in yaml.notes.into_iter().enumerate() {
        if let Err(error) = compile::check_note(&note) {
            diagnostics.push(file_text.refuse_error(&format!("notes[{index}]"), error));
            continue;
        }
        let is_duplicate = notes.contains_key(&note.id);
        diagnostics.extend(file_text.refuse_entry("note", index, &note.id, is_duplicate, []));
        notes.insert(
            note.id,
            pack_defs::world::Note {
                to_ids: note.to_ids,
                place_id: note.place_id,
                text: note.text,
            },
        );
    }
    diagnostics.into_result(pack_defs::world::Def {
        flag_ids: yaml.flag_ids,
        meter_bases: yaml.meter_bases,
        notes,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    #[serde(rename = "flags", default)]
    flag_ids: Vec<String>,
    #[serde(default)]
    meter_bases: BTreeMap<String, i64>,
    #[serde(default)]
    notes: Vec<NoteYaml>,
}
