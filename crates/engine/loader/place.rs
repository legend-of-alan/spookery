//! `world/places/*.md`: a place, and the meters it carries.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, PlaceId};
use crate::game::pack_defs::rule::{Rule, Scope};
use crate::loader::meters::{self, MeterYaml};
use crate::loader::pack_files::Page;
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::{self, schema::RuleYaml};

const SCHEMA: &str = "place";

/// The meters one place file declares, by that file, for `loader::run` to add once the meters
/// every actor carries have loaded.
pub(super) type MetersByFile = Vec<(String, BTreeMap<String, pack_defs::meter::Def>)>;

/// One place page into `places`, its file into `files_by_entity_id` and its meters into `meters`,
/// and its rules.
pub(super) fn add(
    page: Page,
    places: &mut BTreeMap<PlaceId, pack_defs::place::Def>,
    files_by_entity_id: &mut BTreeMap<entity::Id, String>,
    meters: &mut MetersByFile,
    diagnostics: &mut Diagnostics,
) -> Option<Vec<Rule>> {
    let yaml = diagnostics.keep(parse(&page.file, &page.frontmatter))?;
    let page_text = FileText {
        file: &page.file,
        text: &page.text,
    };
    let duplicate_words = ("place", "is already defined", "keep one place with this id");
    let is_duplicate = places.contains_key(yaml.id.as_str());
    if let Some(diagnostic) = is_duplicate
        .then(|| page_text.refuse_duplicate(&yaml.id, "id", Locator::Nowhere, duplicate_words))
    {
        diagnostics.push(diagnostic);
        return None;
    }
    let id: PlaceId = yaml.id.clone().into();
    let entity_id = entity::Id::Place(id.clone());
    files_by_entity_id.insert(entity_id.clone(), page.file.clone());
    if let Some(own) = diagnostics.keep(meters::compile(&page_text, yaml.meters, Some(entity_id))) {
        meters.push((page.file.clone(), own));
    }
    places.insert(
        id,
        pack_defs::place::Def {
            item_counts: yaml.item_counts,
            flag_ids: yaml.flag_ids,
            meter_bases: yaml.meter_bases,
            name: yaml.name.unwrap_or_else(|| yaml.id.clone()),
            gm_notes: yaml.gm_notes,
            body: page.body,
        },
    );
    diagnostics.keep(rule_list::compiler::compile_rules(
        &page.file,
        yaml.rules,
        &Scope::Place(yaml.id),
    ))
}

fn parse(file: &str, frontmatter: &str) -> Result<Yaml, Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged(file, frontmatter, SCHEMA, true)?;
    let file_text = FileText {
        file,
        text: frontmatter,
    };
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
    gm_notes: String,
    #[serde(default)]
    meters: Vec<MeterYaml>,
    #[serde(default)]
    rules: Vec<RuleYaml>,
}
