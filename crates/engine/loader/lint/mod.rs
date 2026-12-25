//! Lints on a pack: cross-file lints on rules, paths, meters, items, triggers, start fields
//! and assets, and the per-rule lints that compile runs (`rule`).

pub(super) mod assets;
pub(super) mod entity_defs;
pub(crate) mod mentions;
pub(super) mod rule;
pub(super) mod start_fields;
mod trigger;

use std::collections::{BTreeMap, BTreeSet};

use spookery_protocol::ControlType;

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::entity::PlaceId;
use crate::game::pack_defs::rule::{ChangeWatch, EffectTemplate, Rules, Scope};
use crate::game::pack_defs::PackDefs;
use crate::loader::map;
use crate::rules::cond;
use crate::rules::travel::exit;

/// Paths whose ends are not places, and items a path names but the pack does not.
pub(super) fn find_unknown_ids_on_paths(
    path_defs: &[pack_defs::path::Def],
    places: &BTreeMap<PlaceId, pack_defs::place::Def>,
    items: &BTreeMap<String, pack_defs::item::Def>,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (index, path_def) in path_defs.iter().enumerate() {
        let arrow = if path_def.bidirectional { "<->" } else { "->" };
        let path_text = format!(
            "{} {arrow} {}",
            path_def.end_place_ids[0], path_def.end_place_ids[1]
        );
        let mut refuse = |field: &str, message: String, hint: &str| {
            let key_path = format!("paths[{index}]{field}");
            diagnostics
                .push(Diagnostic::schema_error(map::FILE, &message, hint).at_key_path(key_path));
        };
        for end_place_id in (path_def.end_place_ids.iter()).filter(|id| !places.contains_key(*id)) {
            let message =
                format!("path '{path_text}' names '{end_place_id}', which is not a place");
            refuse(".path", message, "name a place from world/places");
        }
        for id in path_def.collect_mentions().item_ids {
            if !items.contains_key(id) {
                let message = format!("path '{path_text}' names unknown item '{id}'");
                refuse("", message, &format!("add world/items/{id}.yaml"));
            }
        }
    }
    diagnostics
}

pub(super) fn find_unknown_rule_items(
    rules: &Rules,
    items: &BTreeMap<String, pack_defs::item::Def>,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in rules.iter() {
        for id in rule.collect_mentions().item_ids {
            if items.contains_key(id) {
                continue;
            }
            diagnostics.push(refuse_unknown_item(
                &rule.file,
                id,
                &format!("rules[{}]", rule.index),
            ));
        }
    }
    diagnostics
}

/// Modifier effects naming a modifier `rules/modifiers.yaml` does not define.
pub(super) fn find_unknown_modifiers(
    rules: &Rules,
    modifiers: &BTreeMap<String, pack_defs::modifier::Def>,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in rules.iter() {
        rule.visit_templates(|effect| match effect {
            EffectTemplate::Modifier { id, .. } if !modifiers.contains_key(id) => {
                diagnostics.push(
                    Diagnostic::schema_error(
                        &rule.file,
                        &format!(
                            "rule '{}' applies modifier '{id}', which is not in rules/modifiers.yaml",
                            rule.local_id
                        ),
                        "add the modifier or name one that exists",
                    )
                    .at_key_path(format!("rules[{}]", rule.index)),
                );
            }
            _ => {}
        });
    }
    diagnostics
}

pub(crate) fn refuse_unknown_item(file: &str, id: &str, key_path: &str) -> Diagnostic {
    Diagnostic::schema_error(
        file,
        &format!("unknown item '{id}'"),
        &format!("add world/items/{id}.yaml"),
    )
    .at_key_path(key_path)
}

/// Static warnings and trigger-reach errors on `defs`, whose save lists the flag ids in
/// `saved_flag_ids`.
pub(crate) fn run(defs: &PackDefs, saved_flag_ids: &BTreeSet<&str>) -> Vec<Diagnostic> {
    let mut diagnostics = find_unreachable_places(defs);
    diagnostics.extend(find_teleport_verbs(defs));
    diagnostics.extend(trigger::find_cycles(defs));
    diagnostics.extend(trigger::find_leaks(defs));
    diagnostics.extend(trigger::find_world_change_subjects(defs));
    diagnostics.extend(find_bad_cycle_conds(defs));
    diagnostics.extend(find_long_gm_brief(defs));
    diagnostics.extend(find_unset_flags(defs, saved_flag_ids));
    diagnostics
}

/// Each rule's and each path's conds, with the file and key path that hold them.
fn list_rule_and_path_conds(defs: &PackDefs) -> impl Iterator<Item = (&str, String, &[Cond])> {
    let rules = (defs.rules.iter()).map(|rule| {
        (
            rule.file.as_str(),
            format!("rules[{}].if", rule.index),
            &rule.if_[..],
        )
    });
    let paths = (defs.paths.iter().enumerate())
        .map(|(index, path_def)| (map::FILE, format!("paths[{index}].if"), &path_def.if_[..]));
    rules.chain(paths)
}

/// Flag conds, on a rule or a path, a change rule's flag watch and a path's `revealed_by`, that
/// name an id no rule sets, no `flags:` list starts with and `saved_flag_ids` does not list, so its
/// value never moves: most likely a misspelt id. `open` gets no warning here: the round sets it on
/// paths, not through rules, and `find_missing_components` checks it in a cond.
fn find_unset_flags(defs: &PackDefs, saved_flag_ids: &BTreeSet<&str>) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let start_flag_ids: BTreeSet<&str> = defs
        .list_start_values()
        .flat_map(|start_values| start_values.flag_ids.iter().map(String::as_str))
        .collect();
    let is_ever_set = |id| {
        saved_flag_ids.contains(id)
            || start_flag_ids.contains(id)
            || find_flag_objects(defs, id).next().is_some()
    };
    let hint = "set the flag in a rule or a flags list, or name a flag that is set";
    let build_unset_message =
        |id: &str| format!("names flag '{id}', which no rule or flags list sets and no save holds");
    for (file, key_path, conds) in list_rule_and_path_conds(defs) {
        for cond in conds {
            cond.visit(|cond| {
                let Cond::Flag { id, .. } = cond else {
                    return;
                };
                if id == exit::OPEN_FLAG_ID || is_ever_set(id.as_str()) {
                    return;
                }
                diagnostics.push(
                    Diagnostic::warning(file, &build_unset_message(id), hint)
                        .at_key_path(key_path.clone()),
                );
            });
        }
    }
    for rule in defs.rules.iter() {
        let pack_defs::rule::Kind::Change(ChangeWatch::Flag { id, .. }) = &rule.kind else {
            continue;
        };
        if id != exit::OPEN_FLAG_ID && !is_ever_set(id) {
            let key_path = format!("rules[{}].when", rule.index);
            diagnostics.push(
                Diagnostic::warning(&rule.file, &build_unset_message(id), hint)
                    .at_key_path(key_path),
            );
        }
    }
    for (index, path_def) in defs.paths.iter().enumerate() {
        let Some(id) = path_def
            .revealed_by_flag_id
            .as_deref()
            .filter(|id| !is_ever_set(id))
        else {
            continue;
        };
        let key_path = format!("paths[{index}].revealed_by");
        diagnostics.push(
            Diagnostic::warning(map::FILE, &build_unset_message(id), hint).at_key_path(key_path),
        );
    }
    diagnostics
}

/// The longest `gm_brief`, in characters (about 250 tokens), that `spook check` passes without a
/// warning. A local model under Ollama may have only a few thousand tokens of context, shared on
/// every call by the AI GM's instructions, its tools, the game state and the brief.
const MAX_GM_BRIEF_CHARS: usize = 1000;

/// `gm_brief` past `MAX_GM_BRIEF_CHARS` is a warning, so an author can still go over on purpose.
fn find_long_gm_brief(defs: &PackDefs) -> Option<Diagnostic> {
    let char_count = defs.gm_brief.chars().count();
    (char_count > MAX_GM_BRIEF_CHARS).then(|| {
        Diagnostic::warning(
            "pack.yaml",
            &format!(
                "gm_brief is {char_count} characters, over the cap of {MAX_GM_BRIEF_CHARS} characters"
            ),
            "cut it to the pack's tone, narrative style and story goal",
        )
        .at_key_path("gm_brief")
    })
}

/// `cycle` conds, on a rule or a path, that name no cycle in `world/world.yaml` or have a bound
/// at or past the cycle's length.
fn find_bad_cycle_conds(defs: &PackDefs) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (file, key_path, conds) in list_rule_and_path_conds(defs) {
        let mut cycles = Vec::new();
        for cond in conds {
            cond.visit(|cond| {
                if let Cond::Cycle { id, from, to } = cond {
                    cycles.push((id.as_str(), [from.eval_constant(), to.eval_constant()]));
                }
            });
        }
        for (id, constant_bounds) in cycles {
            let Some(&length_ticks) = defs.world.cycles.get(id) else {
                diagnostics.push(
                    Diagnostic::schema_error(
                        file,
                        &format!("there is no cycle {id}"),
                        "name a cycle from cycles in world/world.yaml, or add it there",
                    )
                    .at_key_path(key_path.clone()),
                );
                continue;
            };
            let is_outside = |bound| cond::build_cycle_tick(bound, length_ticks).is_none();
            if constant_bounds.into_iter().flatten().any(is_outside) {
                diagnostics.push(
                    Diagnostic::schema_error(
                        file,
                        &format!(
                            "cycle bound is not below cycle {id}, which is {length_ticks} ticks"
                        ),
                        "set from and to to ticks of the cycle, below its length",
                    )
                    .at_key_path(key_path.clone()),
                );
            }
        }
    }
    diagnostics
}

/// Places no walk reaches from where a PC starts, including through hidden and locked exits.
fn find_unreachable_places(defs: &PackDefs) -> Vec<Diagnostic> {
    let mut seen_place_ids = BTreeSet::new();
    let pcs = (defs.cast.values()).filter(|def| def.control_type == ControlType::Pc);
    let mut place_id_queue: Vec<&PlaceId> = pcs.map(|def| &def.place_id).collect();
    while let Some(place_id) = place_id_queue.pop() {
        if !seen_place_ids.insert(place_id) {
            continue;
        }
        let exits = defs.paths.list_exits(place_id.as_str());
        place_id_queue.extend(exits.map(|exit| exit.to_place_id()));
    }
    let mut diagnostics = Vec::new();
    for id in defs.places.keys() {
        if seen_place_ids.contains(id) {
            continue;
        }
        diagnostics.push(
            Diagnostic::warning(
                "world/places",
                &format!("place '{id}' has no path from any PC's place"),
                "add a path in world/map.yaml that reaches it",
            )
            .at_key_path(id.clone()),
        );
    }
    diagnostics
}

/// `teleport: true` in the shared verbs file is a warning. Author rules may teleport.
fn find_teleport_verbs(defs: &PackDefs) -> Vec<Diagnostic> {
    defs.rules
        .iter()
        .filter(|rule| {
            rule.scope == Scope::Verb
                && rule
                    .collect_templates()
                    .into_iter()
                    .any(|effect| matches!(effect, EffectTemplate::Move { teleport: true, .. }))
        })
        .map(|rule| {
            Diagnostic::warning(
                &rule.file,
                &format!("verb '{}' teleports", rule.local_id),
                "teleport belongs on an author rule, not in verbs.yaml",
            )
            .at_key_path(format!("rules[{}]", rule.index))
        })
        .collect()
}

/// The entities a rule can make hold flag `id`: the `of` of each flag effect that writes it.
fn find_flag_objects<'d>(
    defs: &'d PackDefs,
    id: &str,
) -> impl Iterator<Item = &'d pack_defs::grammar::Object> {
    let mut objects = Vec::new();
    for rule in defs.rules.iter() {
        rule.visit_templates(|effect| match effect {
            EffectTemplate::Flag {
                of, id: written_id, ..
            } if written_id == id => objects.push(of),
            _ => {}
        });
    }
    objects.into_iter()
}
