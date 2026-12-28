//! `cast/*.yaml`: one cast member.

use std::collections::BTreeMap;

use serde::Deserialize;
use spookery_protocol::Rotation;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::rule::{Rule, Scope};
use crate::loader::meters::{self, MeterYaml};
use crate::loader::refusal::{Diagnostics, FileText, Locator};
use crate::loader::rule_list::{self, schema::RuleYaml};

const SCHEMA: &str = "cast";

/// One cast file into `cast`, its file into `files_by_entity_id`, its own meters into `meters`
/// when those loaded, and its rules.
pub(super) fn add(
    file_text: &FileText<'_>,
    cast: &mut BTreeMap<ActorId, pack_defs::cast::Def>,
    files_by_entity_id: &mut BTreeMap<entity::Id, String>,
    meters: Option<&mut BTreeMap<String, pack_defs::meter::Def>>,
    diagnostics: &mut Diagnostics,
) -> Option<Vec<Rule>> {
    let yaml = diagnostics.keep(parse(file_text))?;
    let control_type = if yaml.control_type == "npc" {
        spookery_protocol::ControlType::Npc
    } else {
        spookery_protocol::ControlType::Pc
    };
    let hint = "keep one cast file with this id";
    let duplicate_words = ("cast id", "is already defined", hint);
    let is_duplicate = cast.contains_key(yaml.id.as_str());
    if let Some(diagnostic) = is_duplicate
        .then(|| file_text.refuse_duplicate(&yaml.id, "id", Locator::Nowhere, duplicate_words))
    {
        diagnostics.push(diagnostic);
        return None;
    }
    let id: ActorId = yaml.id.clone().into();
    let entity_id = entity::Id::Actor(id.clone());
    files_by_entity_id.insert(entity_id.clone(), file_text.file.to_string());
    let own = diagnostics.keep(meters::compile(file_text, yaml.meters, Some(entity_id)));
    if let (Some(meters), Some(own)) = (meters, own) {
        meters::add_own(meters, own, None, file_text, diagnostics);
    }
    cast.insert(
        id.clone(),
        pack_defs::cast::Def {
            control_type,
            area_id: yaml.area_id,
            position: yaml.position,
            rotation: yaml.rotation,
            item_counts: yaml.item_counts,
            flag_ids: yaml.flag_ids,
            meter_bases: yaml.meter_bases,
            name: yaml.name.unwrap_or(yaml.id),
            examine_text: yaml.examine_text,
            idle: yaml.idle,
        },
    );
    diagnostics.keep(rule_list::compiler::compile_rules(
        file_text.file,
        yaml.rules,
        &Scope::Cast(id.into()),
    ))
}

fn parse(file_text: &FileText<'_>) -> Result<Yaml, Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged(file_text.file, file_text.text, SCHEMA, true)?;
    let mut diagnostics = Diagnostics::default();
    let empty_words = ("id is empty", "set id to a short cast id");
    diagnostics.extend(file_text.refuse_empty(&yaml.id, "id", Locator::Key("id:"), empty_words));
    let kind = entity::Id::parse(&yaml.id).map(|entity_id| entity_id.kind());
    if !yaml.id.is_empty() && kind != Some(entity::Kind::Actor) {
        let id = &yaml.id;
        let message = match kind {
            Some(_) => format!("id {id} names another kind of entity, not a cast member"),
            None => format!("id {id} contains ':', which an actor id cannot"),
        };
        diagnostics.push(file_text.refuse_at(
            "id",
            Locator::Key("id:"),
            message,
            "rename this cast member",
        ));
    }
    if yaml.control_type != "npc" && yaml.control_type != "pc" {
        diagnostics.push(file_text.refuse_at(
            "control_type",
            Locator::Key("control_type:"),
            format!(
                "control_type is '{}', which is not npc or pc",
                yaml.control_type
            ),
            "set control_type to npc or pc",
        ));
    }
    diagnostics.into_result(yaml)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    id: String,
    control_type: String,
    #[serde(rename = "area")]
    area_id: AreaId,
    position: Position,
    #[serde(default)]
    rotation: Rotation,
    #[serde(rename = "items", default)]
    item_counts: BTreeMap<String, u32>,
    #[serde(rename = "flags", default)]
    flag_ids: Vec<String>,
    #[serde(default)]
    meter_bases: BTreeMap<String, i64>,
    name: Option<String>,
    #[serde(default)]
    examine_text: String,
    /// The meters only this actor carries.
    #[serde(default)]
    meters: Vec<MeterYaml>,
    idle: Option<pack_defs::cast::IdleProfile>,
    #[serde(default)]
    rules: Vec<RuleYaml>,
}
