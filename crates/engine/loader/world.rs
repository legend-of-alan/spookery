//! `world/world.yaml`: what the world itself starts with, how its game time runs against real
//! time, its cycles, and how high an actor steps.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs;
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::compiler;
use crate::loader::rule_list::schema::NoteYaml;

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
                area_id: note.area_id,
                text: note.text,
            },
        );
    }
    let time = compile_time(&file_text, yaml.time, &mut diagnostics);
    let cycles = compile_cycles(&file_text, yaml.cycles, &mut diagnostics);
    let def = pack_defs::world::Def {
        flag_ids: yaml.flag_ids,
        meter_bases: yaml.meter_bases,
        notes,
        time,
        cycles,
        max_climb: yaml.movement.max_climb,
    };
    diagnostics.into_result((def, note_indexes_by_id))
}

/// The `time:` block over the defaults, each number checked against its least value.
fn compile_time(
    file_text: &FileText,
    yaml: TimeYaml,
    diagnostics: &mut Diagnostics,
) -> pack_defs::world::Time {
    let mut time = pack_defs::world::Time {
        idle_rounds: parse_idle(file_text, yaml.idle, diagnostics),
        ..pack_defs::world::Time::default()
    };
    macro_rules! set_numbers {
        ($($key:ident >= $least:literal),* $(,)?) => {$(
            set_number(file_text, stringify!($key), yaml.$key, &mut time.$key, $least, diagnostics);
        )*};
    }
    set_numbers!(
        round_every_real_seconds >= 1,
        idle_ticks_per_round >= 1,
        live_ticks_per_round >= 0,
        idle_catchup_max_rounds >= 0,
        idle_max_ticks_per_real_hour >= 0,
        max_fastforward_rounds >= 0,
    );
    time
}

/// Each cycle's length in ticks, by its id. A length below one tick is refused.
fn compile_cycles(
    file_text: &FileText,
    yaml: BTreeMap<String, i64>,
    diagnostics: &mut Diagnostics,
) -> BTreeMap<String, u64> {
    let mut cycles = BTreeMap::new();
    for (id, length) in yaml {
        match u64::try_from(length) {
            Ok(ticks) if ticks > 0 => {
                cycles.insert(id, ticks);
            }
            _ => diagnostics.push(file_text.refuse_at(
                &format!("cycles.{id}"),
                Locator::Key(&format!("{id}:")),
                format!("cycle {id} is {length}, which is not a positive length"),
                "give the cycle a length of one tick or more",
            )),
        }
    }
    cycles
}

/// `value` into `slot` when it is at least `least`; otherwise `slot` keeps its default.
fn set_number(
    file_text: &FileText,
    key: &str,
    value: Option<i64>,
    slot: &mut u64,
    least: i64,
    diagnostics: &mut Diagnostics,
) {
    let Some(n) = value else { return };
    if n >= least {
        *slot = n as u64;
        return;
    }
    let message = if n < 0 {
        format!("{key} is {n}, which is below zero")
    } else {
        format!("{key} is 0, which is not a positive interval")
    };
    let hint = match least {
        0 => "use a number that is zero or greater",
        _ => "use a number greater than zero",
    };
    let key_path = format!("time.{key}");
    let at = Locator::Key(&format!("{key}:"));
    diagnostics.push(file_text.refuse_at(&key_path, at, message, hint));
}

fn parse_idle(file_text: &FileText, value: Option<String>, diagnostics: &mut Diagnostics) -> bool {
    match value.as_deref() {
        None | Some("on") => true,
        Some("off") => false,
        Some(other) => {
            diagnostics.push(file_text.refuse_at(
                "time.idle",
                Locator::Key("idle:"),
                format!("idle is '{other}', which is not on or off"),
                "write idle: on or idle: off",
            ));
            true
        }
    }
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
    #[serde(default)]
    time: TimeYaml,
    #[serde(default)]
    cycles: BTreeMap<String, i64>,
    #[serde(default)]
    movement: MovementYaml,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct MovementYaml {
    max_climb: u16,
}

impl Default for MovementYaml {
    fn default() -> Self {
        let max_climb = pack_defs::world::Def::default().max_climb;
        Self { max_climb }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TimeYaml {
    #[serde(default, deserialize_with = "deserialize_idle_word")]
    idle: Option<String>,
    round_every_real_seconds: Option<i64>,
    idle_ticks_per_round: Option<i64>,
    live_ticks_per_round: Option<i64>,
    idle_catchup_max_rounds: Option<i64>,
    idle_max_ticks_per_real_hour: Option<i64>,
    max_fastforward_rounds: Option<i64>,
}

fn deserialize_idle_word<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let word = String::deserialize(deserializer)?;
    Ok(Some(word))
}
