//! The `exits:` of an area file.

use std::collections::BTreeSet;

use serde::Deserialize;
use spookery_protocol::Rotation;

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::AreaId;
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::rule::TargetKind;
use crate::loader::lint::mentions::Mentions;
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::compiler;
use crate::loader::rule_list::schema::CondYaml;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Yaml {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "tile")]
    position: Position,
    #[serde(rename = "to_area")]
    to_area_id: AreaId,
    #[serde(rename = "to_tile")]
    to_position: Position,
    to_rotation: Option<Rotation>,
    #[serde(default, rename = "if")]
    if_: Vec<CondYaml>,
    #[serde(default)]
    locked_text: String,
    #[serde(rename = "revealed_by")]
    revealed_by_flag_id: Option<String>,
}

/// The exits of `area_id` in file order. An empty id, and an id two of them have, is refused.
pub(super) fn compile_list(
    file_text: &FileText,
    area_id: &str,
    exits_yaml: Vec<Yaml>,
) -> Result<Vec<pack_defs::exit::Def>, Vec<Diagnostic>> {
    let mut diagnostics = Diagnostics::default();
    let mut exits = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for (index, yaml) in exits_yaml.into_iter().enumerate() {
        let Some(exit) = diagnostics.keep(compile(file_text, area_id, index, yaml)) else {
            continue;
        };
        if !seen_ids.insert(exit.id.clone()) {
            diagnostics.push(file_text.refuse_at(
                &format!("exits[{index}].id"),
                Locator::Nowhere,
                format!("exit id '{}' is used twice", exit.id),
                "give one of these exits its own id",
            ));
        }
        exits.push(exit);
    }
    diagnostics.into_result(exits)
}

fn compile(
    file_text: &FileText,
    area_id: &str,
    index: usize,
    yaml: Yaml,
) -> Result<pack_defs::exit::Def, Vec<Diagnostic>> {
    let mut diagnostics = Diagnostics::default();
    let id = (yaml.id).unwrap_or_else(|| format!("{area_id}.{}", yaml.to_area_id));
    let empty_words = ("id is empty", "set id to a short exit id, or leave it out");
    let id_key_path = format!("exits[{index}].id");
    diagnostics.extend(file_text.refuse_empty(&id, &id_key_path, Locator::Nowhere, empty_words));
    let if_key_path = format!("exits[{index}].if");
    let mut if_ = Vec::new();
    for cond in &yaml.if_ {
        match compiler::cond::compile(cond) {
            Ok(cond) => if_.push(cond),
            Err(error) => diagnostics.push(file_text.refuse_error(&if_key_path, error)),
        }
    }
    let exit = pack_defs::exit::Def {
        id,
        name: yaml.name,
        position: yaml.position,
        to_area_id: yaml.to_area_id,
        to_position: yaml.to_position,
        to_rotation: yaml.to_rotation,
        if_,
        locked_text: yaml.locked_text,
        revealed_by_flag_id: yaml.revealed_by_flag_id,
    };
    if let Some((key, _)) = (exit.collect_mentions()).find_misplaced_target(TargetKind::None) {
        diagnostics.push(file_text.refuse_at(
            &if_key_path,
            Locator::Nowhere,
            format!(
                "exit '{}' says target in {key}, but an exit has no target",
                exit.id
            ),
            "name self or an id",
        ));
    }
    diagnostics.into_result(exit)
}

impl pack_defs::exit::Def {
    /// The entities, item ids and `target`s the exit's conds and their numbers name.
    pub(super) fn collect_mentions(&self) -> Mentions<'_> {
        let exprs = self.if_.iter().flat_map(|cond| cond.collect_exprs());
        Mentions::of(&self.if_, [], exprs.collect())
    }
}
