//! `world/areas/*.yaml`: an area with its grid, its exits and the items on its floor, and the
//! meters it carries.

use std::collections::BTreeMap;

use serde::Deserialize;
use spookery_protocol::GridView;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, AreaId};
use crate::game::pack_defs::grid::{FloorItemCounts, Position, LISTED_TWICE_TEXT};
use crate::game::pack_defs::rule::{Rule, Scope};
use crate::loader::meters::{self, MeterYaml};
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::{self, schema::RuleYaml};
use crate::loader::{exit, grid};

const SCHEMA: &str = "area";

/// The meters one area file declares, by that file, for `loader::run` to add once the meters
/// every actor carries have loaded.
pub(super) type MetersByFile = Vec<(String, BTreeMap<String, pack_defs::meter::Def>)>;

/// One area file into `areas`, its meters into `meters`, and its rules.
pub(super) fn add(
    file_text: &FileText<'_>,
    areas: &mut BTreeMap<AreaId, pack_defs::area::Def>,
    meters: &mut MetersByFile,
    diagnostics: &mut Diagnostics,
) -> Option<Vec<Rule>> {
    let yaml = diagnostics.keep(parse(file_text))?;
    let duplicate_words = ("area", "is already defined", "keep one area with this id");
    let is_duplicate = areas.contains_key(yaml.id.as_str());
    if let Some(diagnostic) = is_duplicate
        .then(|| file_text.refuse_duplicate(&yaml.id, "id", Locator::Nowhere, duplicate_words))
    {
        diagnostics.push(diagnostic);
        return None;
    }
    let id: AreaId = yaml.id.clone().into();
    let entity_id = entity::Id::Area(id.clone());
    if let Some(own) = diagnostics.keep(meters::compile(file_text, yaml.meters, Some(entity_id))) {
        meters.push((file_text.file.to_string(), own));
    }
    let dir = file_text.file.rsplit_once('/').map_or("", |(dir, _)| dir);
    let grid = diagnostics.keep(grid::compile(file_text, yaml.grid));
    let exits = diagnostics.keep(exit::compile_list(file_text, &yaml.id, yaml.exits));
    let floor_item_counts = diagnostics.keep(compile_floor_items(file_text, yaml.floor_items));
    let (Some(grid), Some(exits), Some(floor_item_counts)) = (grid, exits, floor_item_counts)
    else {
        return None;
    };
    areas.insert(
        id,
        pack_defs::area::Def {
            grid,
            entry_position: yaml.entry_position,
            exits,
            floor_item_counts,
            flag_ids: yaml.flag_ids,
            meter_bases: yaml.meter_bases,
            name: yaml.name.unwrap_or_else(|| yaml.id.clone()),
            gm_notes: yaml.gm_notes,
            description: yaml.description,
            file: file_text.file.to_string(),
            mesh_path: format!("{dir}/{}", yaml.mesh_file),
        },
    );
    diagnostics.keep(rule_list::compiler::compile_rules(
        file_text.file,
        yaml.rules,
        &Scope::Area(yaml.id),
    ))
}

/// How many of each item lies on each tile. One item listed twice on a tile is refused.
fn compile_floor_items(
    file_text: &FileText,
    floor_items_yaml: Vec<FloorItemYaml>,
) -> Result<FloorItemCounts, Vec<Diagnostic>> {
    let mut diagnostics = Diagnostics::default();
    let mut floor_item_counts = BTreeMap::new();
    for (index, item) in floor_items_yaml.into_iter().enumerate() {
        let [x, y] = item.position;
        let message = format!("item '{}' {LISTED_TWICE_TEXT} {x},{y}", item.id);
        if (floor_item_counts.insert((item.position, item.id), item.count)).is_some() {
            let key_path = format!("items[{index}]");
            let hint = "keep one entry and set its count";
            diagnostics.push(file_text.refuse_at(&key_path, Locator::Nowhere, message, hint));
        }
    }
    diagnostics.into_result(floor_item_counts)
}

fn parse(file_text: &FileText<'_>) -> Result<Yaml, Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged(file_text.file, file_text.text, SCHEMA, true)?;
    let mut diagnostics = Diagnostics::default();
    let empty_words = ("id is empty", "set id to a short area id");
    diagnostics.extend(file_text.refuse_empty(&yaml.id, "id", Locator::Key("id:"), empty_words));
    diagnostics.into_result(yaml)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    id: String,
    grid: GridView,
    #[serde(rename = "entry_tile")]
    entry_position: Option<Position>,
    #[serde(default)]
    exits: Vec<exit::Yaml>,
    #[serde(rename = "items", default)]
    floor_items: Vec<FloorItemYaml>,
    #[serde(rename = "flags", default)]
    flag_ids: Vec<String>,
    #[serde(default)]
    meter_bases: BTreeMap<String, i64>,
    name: Option<String>,
    #[serde(default)]
    description: String,
    /// The `.glb` file beside this one that a client draws the area with.
    #[serde(rename = "mesh")]
    mesh_file: String,
    #[serde(default)]
    gm_notes: String,
    #[serde(default)]
    meters: Vec<MeterYaml>,
    #[serde(default)]
    rules: Vec<RuleYaml>,
}

/// `count` of item `id` lying on a tile.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FloorItemYaml {
    id: String,
    #[serde(rename = "tile")]
    position: Position,
    #[serde(default = "build_default_count")]
    count: u32,
}

fn build_default_count() -> u32 {
    1
}
