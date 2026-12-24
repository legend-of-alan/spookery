//! `world/items/*.yaml`: one item, which is gear when it names a slot.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::parse_tagged;
use crate::game::pack_defs;
use crate::game::pack_defs::rule::{Rule, Scope};
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::{self, schema::RuleYaml};
use crate::loader::slots;

const SCHEMA: &str = "item";

/// One item file into `items`, and its rules. The item is kept even when its rules do not
/// compile, so a later item with the same id is still refused. `slot_ids` are the pack's slots when
/// those loaded.
pub(super) fn add(
    file_text: &FileText<'_>,
    slot_ids: Option<&[String]>,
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
    let unknown_slot_id = (yaml.slot_id.as_ref())
        .filter(|slot_id| slot_ids.is_some_and(|slot_ids| !slot_ids.contains(slot_id)));
    if let Some(slot_id) = unknown_slot_id {
        diagnostics.push(file_text.refuse_at(
            "slot",
            Locator::Key("slot:"),
            format!("slot '{slot_id}' is not in {}", slots::FILE),
            "name a slot that file lists, or add this one to it",
        ));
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
            slot_id: yaml.slot_id,
            examine: yaml.examine,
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
    examine: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(rename = "slot")]
    slot_id: Option<String>,
    #[serde(default)]
    rules: Vec<RuleYaml>,
}
