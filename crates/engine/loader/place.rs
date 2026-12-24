//! `world/places/*.yaml`: a place, and the meters it carries.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, PlaceId};
use crate::game::pack_defs::rule::{Rule, Scope};
use crate::loader::meters::{self, MeterYaml};
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::{self, schema::RuleYaml};

const SCHEMA: &str = "place";

/// The meters one place file declares, by that file, for `loader::run` to add once the meters
/// every actor carries have loaded.
pub(super) type MetersByFile = Vec<(String, BTreeMap<String, pack_defs::meter::Def>)>;

/// One place file into `places`, its file into `files_by_entity_id` and its meters into `meters`,
/// and its rules.
pub(super) fn add(
    file_text: &FileText<'_>,
    places: &mut BTreeMap<PlaceId, pack_defs::place::Def>,
    files_by_entity_id: &mut BTreeMap<entity::Id, String>,
    meters: &mut MetersByFile,
    diagnostics: &mut Diagnostics,
) -> Option<Vec<Rule>> {
    let yaml = diagnostics.keep(parse(file_text))?;
    let duplicate_words = ("place", "is already defined", "keep one place with this id");
    let is_duplicate = places.contains_key(yaml.id.as_str());
    if let Some(diagnostic) = is_duplicate
        .then(|| file_text.refuse_duplicate(&yaml.id, "id", Locator::Nowhere, duplicate_words))
    {
        diagnostics.push(diagnostic);
        return None;
    }
    let id: PlaceId = yaml.id.clone().into();
    let entity_id = entity::Id::Place(id.clone());
    files_by_entity_id.insert(entity_id.clone(), file_text.file.to_string());
    if let Some(own) = diagnostics.keep(meters::compile(file_text, yaml.meters, Some(entity_id))) {
        meters.push((file_text.file.to_string(), own));
    }
    let build_scene = |scene: String| {
        let dir = file_text.file.rsplit_once('/').map_or("", |(dir, _)| dir);
        pack_defs::place::Scene {
            place_file: file_text.file.to_string(),
            file: format!("{dir}/{scene}"),
        }
    };
    places.insert(
        id,
        pack_defs::place::Def {
            item_counts: yaml.item_counts,
            flag_ids: yaml.flag_ids,
            meter_bases: yaml.meter_bases,
            name: yaml.name.unwrap_or_else(|| yaml.id.clone()),
            gm_notes: yaml.gm_notes,
            description: yaml.description,
            scene: yaml.scene.map(build_scene),
        },
    );
    diagnostics.keep(rule_list::compiler::compile_rules(
        file_text.file,
        yaml.rules,
        &Scope::Place(yaml.id),
    ))
}

fn parse(file_text: &FileText<'_>) -> Result<Yaml, Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged(file_text.file, file_text.text, SCHEMA, true)?;
    let mut diagnostics = Diagnostics::default();
    let empty_words = ("id is empty", "set id to a short place id");
    diagnostics.extend(file_text.refuse_empty(&yaml.id, "id", Locator::Key("id:"), empty_words));
    diagnostics.into_result(yaml)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    id: String,
    #[serde(rename = "items", default)]
    item_counts: BTreeMap<String, u32>,
    #[serde(rename = "flags", default)]
    flag_ids: Vec<String>,
    #[serde(default)]
    meter_bases: BTreeMap<String, i64>,
    name: Option<String>,
    #[serde(default)]
    description: String,
    /// The `.glb` file beside this one that a client draws the place with.
    scene: Option<String>,
    #[serde(default)]
    gm_notes: String,
    #[serde(default)]
    meters: Vec<MeterYaml>,
    #[serde(default)]
    rules: Vec<RuleYaml>,
}
