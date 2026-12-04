//! `story/*.yaml`: rules that belong to no place, cast member or item, and the meters the story
//! carries.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, StoryId};
use crate::game::pack_defs::rule::{Rule, Scope};
use crate::loader::meters::{self, MeterYaml};
use crate::loader::pack_files;
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::{self, rule_yaml::RuleYaml};

const SCHEMA: &str = "story";

/// Every `story/*.yaml` file in file-name order: its rules compiled, its file added to
/// `files_by_entity_id`, and its meters added to `meters` when those loaded. A file with an empty
/// id, or an id an earlier file has, is refused and skipped. A pack without `story/` has none.
pub(super) fn load_dir(
    root: &Path,
    files_by_entity_id: &mut BTreeMap<entity::Id, String>,
    mut meters: Option<&mut BTreeMap<String, pack_defs::meter::Def>>,
    world_meters: Option<&BTreeMap<String, pack_defs::meter::Def>>,
    diagnostics: &mut Diagnostics,
) -> (Vec<Rule>, BTreeMap<StoryId, pack_defs::story::Def>) {
    let dir = root.join("story");
    let mut files = Vec::new();
    if dir.is_dir() && pack_files::collect(&dir, root, &mut files).is_err() {
        diagnostics.push(pack_files::refuse_unreadable_dir("story"));
    }
    let mut rules = Vec::new();
    let mut stories = BTreeMap::new();
    for (file, bytes) in files {
        if !file.ends_with(".yaml") {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            diagnostics.push(Diagnostic::schema_error(
                &file,
                "this file is not UTF-8 text",
                "save it as UTF-8",
            ));
            continue;
        };
        let Some(yaml) = diagnostics.keep(parse_tagged::<Yaml>(&file, text, SCHEMA, true)) else {
            continue;
        };
        let file_text = FileText { file: &file, text };
        let empty_words = ("id is empty", "set id to a short story id");
        let duplicate_words = ("story", "is already defined", "keep one story with this id");
        let is_duplicate = stories.contains_key(yaml.id.as_str());
        let at = Locator::Key("id:");
        let diagnostic = file_text
            .refuse_empty(&yaml.id, "id", at, empty_words)
            .or_else(|| {
                is_duplicate
                    .then(|| file_text.refuse_duplicate(&yaml.id, "id", at, duplicate_words))
            });
        if let Some(diagnostic) = diagnostic {
            diagnostics.push(diagnostic);
            continue;
        }
        let id: StoryId = yaml.id.clone().into();
        let entity_id = entity::Id::Story(id.clone());
        files_by_entity_id.insert(entity_id.clone(), file.clone());
        let own = diagnostics.keep(meters::compile(&file_text, yaml.meters, Some(entity_id)));
        if let (Some(meters), Some(own)) = (meters.as_deref_mut(), own) {
            meters::add_own(meters, own, world_meters, &file_text, diagnostics);
        }
        let name = yaml.name.unwrap_or_else(|| yaml.id.clone());
        stories.insert(
            id,
            pack_defs::story::Def {
                flag_ids: yaml.flag_ids,
                meter_bases: yaml.meter_bases,
                name,
            },
        );
        let compiled =
            rule_list::compiler::compile_rules(&file, yaml.rules, &Scope::Story(yaml.id));
        rules.extend(diagnostics.keep(compiled).unwrap_or_default());
    }
    (rules, stories)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    id: String,
    #[serde(rename = "flags", default)]
    flag_ids: Vec<String>,
    #[serde(default)]
    meter_bases: BTreeMap<String, i64>,
    name: Option<String>,
    /// The meters only this story carries.
    #[serde(default)]
    meters: Vec<MeterYaml>,
    #[serde(default)]
    rules: Vec<RuleYaml>,
}
