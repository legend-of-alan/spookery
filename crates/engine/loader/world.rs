//! `world/world.yaml`: what the world itself starts with.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs;
use crate::loader::refusal::{Diagnostics, FileText};
use crate::loader::rule_list::compiler;
use crate::loader::rule_list::rule_yaml::NoteYaml;

pub(super) const FILE: &str = "world/world.yaml";
const SCHEMA: &str = "world";

/// The world's def, and each note's index in the file by its id.
pub(super) fn load(
    text: &str,
) -> Result<(pack_defs::world::Def, BTreeMap<String, usize>), Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged(FILE, text, SCHEMA, false)?;
    let file_text = FileText { file: FILE, text };
    let mut diagnostics = Diagnostics::default();
    let mut notes = BTreeMap::new();
    let mut note_indexes_by_id = BTreeMap::new();
    for (index, note) in yaml.notes.into_iter().enumerate() {
        if let Err(error) = compiler::check_note(&note) {
            diagnostics.push(file_text.refuse_error(&format!("notes[{index}]"), error));
            continue;
        }
        let is_duplicate = notes.contains_key(&note.id);
        diagnostics.extend(file_text.refuse_entry("note", index, &note.id, is_duplicate, []));
        note_indexes_by_id.insert(note.id.clone(), index);
        notes.insert(
            note.id,
            pack_defs::world::Note {
                to_ids: note.to_ids,
                place_id: note.place_id,
                text: note.text,
            },
        );
    }
    let def = pack_defs::world::Def {
        flag_ids: yaml.flag_ids,
        meter_bases: yaml.meter_bases,
        notes,
    };
    diagnostics.into_result((def, note_indexes_by_id))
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
