//! `world/map.yaml`: every path between areas, and the index of each area's exits.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::cost::Cost;
use crate::game::pack_defs::entity::{AreaId, PathId};
use crate::game::pack_defs::expr::Expr;
use crate::game::pack_defs::rule::TargetKind;
use crate::loader::lint::mentions;
use crate::loader::refusal::{Diagnostics, FileText};
use crate::loader::rule_list;

/// The one pack file that lists the paths.
pub(super) const FILE: &str = "world/map.yaml";
const SCHEMA: &str = "map";

/// Every entry under `paths:`, in file order, or the refusals of the entries that do not compile.
pub(super) fn load(text: &str) -> Result<Vec<pack_defs::path::Def>, Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged(FILE, text, SCHEMA, true)?;
    let mut diagnostics = Diagnostics::default();
    let path_defs = (yaml.paths.iter().enumerate())
        .filter_map(|(index, entry)| diagnostics.keep(compile(index, entry)))
        .collect();
    diagnostics.into_result(path_defs)
}

/// The `index`th entry under `paths:`: its ends, its id, its name, its cost and its `if`.
fn compile(index: usize, entry: &PathYaml) -> Result<pack_defs::path::Def, Vec<Diagnostic>> {
    let file_text = FileText::without_text(FILE);
    let refuse = |field: &str, message: &str, hint: &str| {
        vec![Diagnostic::schema_error(FILE, message, hint)
            .at_key_path(format!("paths[{index}]{field}"))]
    };
    let Some((end_area_ids, bidirectional)) = split_ends(&entry.path) else {
        let message = format!(
            "path '{}' needs two area ids joined by -> or <->",
            entry.path
        );
        return Err(refuse(
            ".path",
            &message,
            "write a -> b, or a <-> b for both ways",
        ));
    };
    let id = match entry.id.as_deref() {
        None => PathId::from(format!("{}.{}", end_area_ids[0], end_area_ids[1])),
        Some(id) if !id.is_empty() && !id.contains('.') => PathId::from(id),
        Some(id) => {
            let message = format!("path id '{id}' is not one word");
            let hint = "write the id as one word with no dot, or leave it out";
            return Err(refuse(".id", &message, hint));
        }
    };
    let cost = match &entry.cost {
        Some(yaml) => rule_list::compiler::compile_cost(yaml).map_err(|error| {
            vec![file_text.refuse_error(&format!("paths[{index}].cost"), error)]
        })?,
        None => Cost {
            ticks: Expr::Num(0),
            meters: Vec::new(),
            items: Vec::new(),
        },
    };
    let mut diagnostics = Diagnostics::default();
    let if_ = (entry.if_.iter())
        .filter_map(|cond| {
            let push_error = |error| {
                diagnostics.push(file_text.refuse_error(&format!("paths[{index}].if"), error))
            };
            rule_list::compiler::compile_cond(cond)
                .map_err(push_error)
                .ok()
        })
        .collect();
    diagnostics.into_result(())?;
    let path_def = pack_defs::path::Def {
        id,
        flag_ids: entry.flag_ids.clone(),
        meter_bases: entry.meter_bases.clone(),
        name: entry.name.clone(),
        end_area_ids,
        bidirectional,
        cost,
        if_,
        locked_text: entry.locked_text.clone(),
        revealed_by_flag_id: entry.revealed_by_flag_id.clone(),
    };
    if let Some((key, _)) = path_def
        .collect_mentions()
        .find_misplaced_target(TargetKind::None)
    {
        let message = format!(
            "path '{}' says target in {key}, but an exit has no target",
            entry.path
        );
        return Err(refuse(
            "",
            &message,
            "an exit is walked, not targeted; name self or an id",
        ));
    }
    Ok(path_def)
}

/// `a -> b` or `a <-> b` as its two area ids and whether it goes both ways, or `None` for
/// any other line.
fn split_ends(line: &str) -> Option<([AreaId; 2], bool)> {
    let (bidirectional, (first, second)) = match line.split_once("<->") {
        Some(ends) => (true, ends),
        None => (false, line.split_once("->")?),
    };
    let parse_area_id = |end: &str| {
        let end = end.trim();
        (!end.is_empty() && !end.contains(char::is_whitespace)).then(|| AreaId::from(end))
    };
    Some((
        [parse_area_id(first)?, parse_area_id(second)?],
        bidirectional,
    ))
}

impl pack_defs::path::Def {
    /// Every number the path holds: its cost's, then its conds'.
    pub(super) fn collect_exprs(&self) -> Vec<&Expr> {
        let cond_numbers = self.if_.iter().flat_map(Cond::collect_exprs);
        self.cost.collect_exprs().chain(cond_numbers).collect()
    }

    /// The entities, item ids and `target`s the path's conds, cost and numbers name.
    pub(super) fn collect_mentions(&self) -> mentions::Mentions<'_> {
        mentions::Mentions::of(&self.if_, [&self.cost], self.collect_exprs())
    }
}

impl pack_defs::path::Paths {
    /// Index each path's id and each area's exits from `path_defs`, in file order: a path goes
    /// under its first area, and under its second too when it goes both ways. Two paths with one
    /// id are refused.
    pub(super) fn new(path_defs: Vec<pack_defs::path::Def>) -> Result<Self, Vec<Diagnostic>> {
        let mut exit_def_indexes_by_area_id: BTreeMap<AreaId, Vec<usize>> = BTreeMap::new();
        let mut def_index_by_path_id = BTreeMap::new();
        let mut diagnostics = Diagnostics::default();
        for (index, path_def) in path_defs.iter().enumerate() {
            if def_index_by_path_id
                .insert(path_def.id.clone(), index)
                .is_some()
            {
                let id_from_ends = path_def.id.as_str().contains('.');
                let field = if id_from_ends { ".path" } else { ".id" };
                let message = format!("path id '{}' is used twice", path_def.id);
                let key_path = format!("paths[{index}]{field}");
                let hint = "give one of these paths its own id";
                diagnostics
                    .push(Diagnostic::schema_error(FILE, &message, hint).at_key_path(key_path));
            }
            let ends = path_def.end_area_ids.iter();
            for from_area_id in ends.take(if path_def.bidirectional { 2 } else { 1 }) {
                (exit_def_indexes_by_area_id.entry(from_area_id.clone()))
                    .or_default()
                    .push(index);
            }
        }
        diagnostics.into_result(())?;
        Ok(Self {
            path_defs,
            exit_def_indexes_by_area_id,
            def_index_by_path_id,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    paths: Vec<PathYaml>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathYaml {
    path: String,
    id: Option<String>,
    #[serde(rename = "flags", default)]
    flag_ids: Vec<String>,
    #[serde(default)]
    meter_bases: BTreeMap<String, i64>,
    name: Option<String>,
    cost: Option<rule_list::schema::CostYaml>,
    #[serde(default, rename = "if")]
    if_: Vec<rule_list::schema::CondYaml>,
    #[serde(default)]
    locked_text: String,
    #[serde(rename = "revealed_by")]
    revealed_by_flag_id: Option<String>,
}
