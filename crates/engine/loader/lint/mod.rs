//! Lints on a pack: cross-file lints on rules, exits, tiles, meters, items, triggers, start
//! fields and assets, and the per-rule lints that compile runs (`rule`).

pub(super) mod assets;
pub(super) mod entity_defs;
pub(super) mod grid;
pub(crate) mod mentions;
pub(super) mod rule;
pub(super) mod start_fields;
mod trigger;

use std::collections::{BTreeMap, BTreeSet};

use spookery_protocol::ControlType;

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::entity::AreaId;
use crate::game::pack_defs::rule::{ChangeWatch, EffectTemplate, MoveTemplate, Rules, Scope};
use crate::game::pack_defs::PackDefs;
use crate::rules::cond;

/// Items a rule or an exit names but the pack does not define.
pub(super) fn find_unknown_items(
    rules: &Rules,
    areas: &BTreeMap<AreaId, pack_defs::area::Def>,
    items: &BTreeMap<String, pack_defs::item::Def>,
) -> Vec<Diagnostic> {
    let rules = (rules.iter()).map(|rule| {
        let key_path = format!("rules[{}]", rule.index);
        (rule.file.as_str(), key_path, rule.collect_mentions())
    });
    let exits =
        list_exits(areas).map(|(file, key_path, exit)| (file, key_path, exit.collect_mentions()));
    let mut diagnostics = Vec::new();
    for (file, key_path, mentions) in rules.chain(exits) {
        let unknown_ids = (mentions.item_ids.into_iter()).filter(|id| !items.contains_key(*id));
        diagnostics.extend(unknown_ids.map(|id| refuse_unknown_item(file, id, &key_path)));
    }
    diagnostics
}

/// Each area's exits, with the file and key path that hold them.
fn list_exits(
    areas: &BTreeMap<AreaId, pack_defs::area::Def>,
) -> impl Iterator<Item = (&str, String, &pack_defs::exit::Def)> {
    areas.values().flat_map(|area| {
        (area.exits.iter().enumerate())
            .map(|(index, exit)| (area.file.as_str(), format!("exits[{index}]"), exit))
    })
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
    let mut diagnostics = find_unreachable_areas(defs);
    diagnostics.extend(find_teleport_verbs(defs));
    diagnostics.extend(trigger::find_cycles(defs));
    diagnostics.extend(trigger::find_leaks(defs));
    diagnostics.extend(trigger::find_world_change_subjects(defs));
    diagnostics.extend(find_bad_cycle_conds(defs));
    diagnostics.extend(find_long_gm_brief(defs));
    diagnostics.extend(find_unset_flags(defs, saved_flag_ids));
    diagnostics
}

/// Each rule's, each factor's and each exit's conds, with the file and key path that hold them.
fn list_rule_and_exit_conds(defs: &PackDefs) -> impl Iterator<Item = (&str, String, &[Cond])> {
    let rules = defs.rules.iter().flat_map(|rule| {
        let key_path = format!("rules[{}]", rule.index);
        let own_conds = (format!("{key_path}.if"), &rule.if_[..]);
        let factor_conds = rule.factors.iter().enumerate().map(move |(index, factor)| {
            let key_path = format!("{key_path}.factors[{index}].if");
            (key_path, &factor.if_[..])
        });
        let conds = std::iter::once(own_conds).chain(factor_conds);
        conds.map(|(key_path, conds)| (rule.file.as_str(), key_path, conds))
    });
    let exits = list_exits(&defs.areas)
        .map(|(file, key_path, exit)| (file, format!("{key_path}.if"), &exit.if_[..]));
    rules.chain(exits)
}

/// Flag conds, on a rule or an exit, a change rule's flag watch and an exit's `revealed_by`, that
/// name an id no rule sets, no `flags:` list starts with and `saved_flag_ids` does not list, so its
/// value never moves: most likely a misspelt id.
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
    for (file, key_path, conds) in list_rule_and_exit_conds(defs) {
        for cond in conds {
            cond.visit(|cond| {
                let Cond::Flag { id, .. } = cond else {
                    return;
                };
                if is_ever_set(id.as_str()) {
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
        if !is_ever_set(id) {
            let key_path = format!("rules[{}].when", rule.index);
            diagnostics.push(
                Diagnostic::warning(&rule.file, &build_unset_message(id), hint)
                    .at_key_path(key_path),
            );
        }
    }
    for (file, key_path, exit) in list_exits(&defs.areas) {
        let flag_id = exit.revealed_by_flag_id.as_deref();
        diagnostics.extend(flag_id.filter(|id| !is_ever_set(id)).map(|id| {
            Diagnostic::warning(file, &build_unset_message(id), hint)
                .at_key_path(format!("{key_path}.revealed_by"))
        }));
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

/// `cycle` conds, on a rule or an exit, that name no cycle in `world/world.yaml` or have a bound
/// at or past the cycle's length.
fn find_bad_cycle_conds(defs: &PackDefs) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (file, key_path, conds) in list_rule_and_exit_conds(defs) {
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

/// Areas no chain of exits reaches from where a PC starts, including through hidden and locked
/// exits.
fn find_unreachable_areas(defs: &PackDefs) -> Vec<Diagnostic> {
    let mut seen_area_ids = BTreeSet::new();
    let pcs = (defs.cast.values()).filter(|def| def.control_type == ControlType::Pc);
    let mut area_id_queue: Vec<&AreaId> = pcs.map(|def| &def.area_id).collect();
    while let Some(area_id) = area_id_queue.pop() {
        if !seen_area_ids.insert(area_id) {
            continue;
        }
        let exits = defs
            .areas
            .get(area_id)
            .into_iter()
            .flat_map(|area| &area.exits);
        area_id_queue.extend(exits.map(|exit| &exit.to_area_id));
    }
    let mut diagnostics = Vec::new();
    for id in defs.areas.keys() {
        if seen_area_ids.contains(id) {
            continue;
        }
        diagnostics.push(
            Diagnostic::warning(
                "world/areas",
                &format!("area '{id}' has no way in from any PC's area"),
                "add an exit to it in an area a PC can reach",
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
                && rule.collect_templates().into_iter().any(|effect| {
                    matches!(effect, EffectTemplate::Move(MoveTemplate::Teleport { .. }))
                })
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
