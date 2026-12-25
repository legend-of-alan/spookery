//! `world/items/*.yaml`: one item, which is equipment when it names an `equipment_slot`.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::parse_tagged;
use crate::game::pack_defs;
use crate::game::pack_defs::item::EquipmentSlot;
use crate::game::pack_defs::rule::{Rule, Scope};
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::{self, schema::RuleYaml};

const SCHEMA: &str = "item";

/// One item file into `items`, and its rules. The item is added even when its rules do not
/// compile, so a later item with the same id is still refused.
pub(super) fn add(
    file_text: &FileText<'_>,
    items: &mut BTreeMap<String, pack_defs::item::Def>,
    diagnostics: &mut Diagnostics,
) -> Option<Vec<Rule>> {
    let yaml: Yaml =
        diagnostics.keep(parse_tagged(file_text.file, file_text.text, SCHEMA, true))?;
    let empty_words = ("an item id is empty", "set id to a short item id");
    let duplicate_words = ("item", "is already defined", "keep one item with this id");
    let is_duplicate = items.contains_key(&yaml.id);
    let diagnostic = file_text
        .refuse_empty(&yaml.id, "", Locator::Nowhere, empty_words)
        .or_else(|| {
            is_duplicate.then(|| {
                file_text.refuse_duplicate(&yaml.id, "", Locator::Nowhere, duplicate_words)
            })
        });
    if let Some(diagnostic) = diagnostic {
        diagnostics.push(diagnostic);
        return None;
    }
    let rules = rule_list::compiler::compile_rules(
        file_text.file,
        yaml.rules,
        &Scope::Item(yaml.id.clone()),
    );
    items.insert(
        yaml.id.clone(),
        pack_defs::item::Def {
            name: yaml.name.unwrap_or(yaml.id),
            tags: yaml.tags,
            equipment_slot: yaml.equipment_slot,
            examine_text: yaml.examine_text,
        },
    );
    diagnostics.keep(rules)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    id: String,
    name: Option<String>,
    #[serde(default)]
    examine_text: String,
    #[serde(default)]
    tags: Vec<String>,
    equipment_slot: Option<EquipmentSlot>,
    #[serde(default)]
    rules: Vec<RuleYaml>,
}
