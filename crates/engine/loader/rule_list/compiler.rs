//! The compile step that turns a rule list's typed YAML into rules.

use serde_saphyr::Spanned;
use spookery_protocol::{is_built_in, Role};

use crate::diagnostic::Diagnostic;
use crate::game::entity::component;
use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::cost::Cost;
use crate::game::pack_defs::expr::{Expr, FileLocation};
use crate::game::pack_defs::rule::{
    ChangeWatch, EffectTemplate, MoveDestination, Rule, Scope, ShowAudience, TargetKind,
};
use crate::loader::lint;
use crate::loader::refusal::{build_file_location, CompileError, Diagnostics, FileText, Locator};
use crate::rules::expr;

use super::schema::{
    ChangeYaml, CondYaml, CostYaml, CountsYaml, EffectYaml, ExprYaml, IfYaml, NoteYaml, RuleYaml,
    WhenYaml,
};

pub(in crate::loader) fn compile_rules(
    file: &str,
    entries: Vec<RuleYaml>,
    scope: &Scope,
) -> Result<Vec<Rule>, Vec<Diagnostic>> {
    let file_text = FileText::without_text(file);
    let mut diagnostics = Diagnostics::default();
    let mut rules: Vec<Rule> = Vec::new();
    let mut verb_ids = Vec::new();
    for (index, entry) in entries.into_iter().enumerate() {
        let Some(rule) = diagnostics.keep(compile_rule(file, index, entry, scope)) else {
            continue;
        };
        if let pack_defs::rule::Kind::Verb { verb_id, .. } = &rule.kind {
            let hint = "keep one rule for that verb in this file";
            let duplicate_words = ("two verb rules for", "at the same level", hint);
            let is_duplicate = verb_ids.contains(verb_id);
            diagnostics.extend(is_duplicate.then(|| {
                file_text.refuse_duplicate(verb_id, "", Locator::Nowhere, duplicate_words)
            }));
            verb_ids.push(verb_id.clone());
        }
        let duplicate_words = ("rule", "is listed twice", "keep one rule with this id");
        let is_duplicate = rules.iter().any(|earlier| earlier.id == rule.id);
        diagnostics.extend(is_duplicate.then(|| {
            file_text.refuse_duplicate(&rule.local_id, "", Locator::Nowhere, duplicate_words)
        }));
        rules.push(rule);
    }
    diagnostics.into_result(rules)
}

fn compile_rule(
    file: &str,
    index: usize,
    entry: RuleYaml,
    scope: &Scope,
) -> Result<Rule, Vec<Diagnostic>> {
    let file_text = FileText::without_text(file);
    let mut diagnostics = Diagnostics::default();
    let local_id = entry.id.value.clone();
    if local_id.is_empty() || local_id == "say" {
        diagnostics.push(file_text.refuse_at_rule_id(
            index,
            &entry.id,
            "a rule id is empty or is say".into(),
            "set id to a short rule id; say is speech",
        ));
    }
    let kind = match compile_kind(&entry.when.value, scope) {
        Ok(kind) => Some(kind),
        Err(message) => {
            diagnostics.push(file_text.refuse_at(
                &format!("rules[{index}].when"),
                Locator::FileLocation(build_file_location(&entry.when)),
                message,
                "set when to habit, a verb, or a change",
            ));
            None
        }
    };
    let if_ = match entry.if_.as_ref().map(compile_conds).transpose() {
        Ok(list) => list.unwrap_or_default(),
        Err(error) => {
            diagnostics.push(file_text.refuse_error("", error));
            Vec::new()
        }
    };
    let start_cost = match entry.cost.as_ref().map(compile_cost).transpose() {
        Ok(cost) => cost,
        Err(error) => {
            diagnostics.push(file_text.refuse_error("", error));
            None
        }
    };
    let end_cost_yaml = entry.end.as_ref().and_then(|end| end.cost.as_ref());
    let end_cost = match end_cost_yaml.map(compile_cost).transpose() {
        Ok(Some(_)) if end_cost_yaml.is_some_and(|cost| cost.ticks.is_some()) => {
            diagnostics.push(Diagnostic::schema_error(
                file,
                &format!("rule '{local_id}' has ticks in its end cost"),
                "put the action's ticks in cost; the end takes no time",
            ));
            None
        }
        Ok(cost) => cost,
        Err(error) => {
            diagnostics.push(file_text.refuse_error("", error));
            None
        }
    };
    let mut lets: Vec<_> = entry.lets.iter().collect();
    lets.sort_by_key(|(_, number)| (number.referenced.line(), number.referenced.column()));
    let lets = (lets.into_iter())
        .map(|(id, number)| compile_let(id, number))
        .collect::<Result<Vec<_>, CompileError>>();
    let lets = match lets {
        Ok(lets) => lets,
        Err(error) => {
            diagnostics.push(file_text.refuse_error("", error));
            Vec::new()
        }
    };
    let attempt = match (entry.attempt.as_ref())
        .map(|yaml| compile_attempt(&yaml.total, &yaml.success_at, yaml.partial_at.as_ref()))
        .transpose()
    {
        Ok(attempt) => attempt,
        Err(error) => {
            diagnostics.push(file_text.refuse_error("", error));
            None
        }
    };
    let do_ = diagnostics.keep(compile_effect_templates(file, &entry.do_));
    let success = diagnostics.keep(compile_effect_templates(file, &entry.success));
    let partial = diagnostics.keep(compile_effect_templates(file, &entry.partial));
    let miss = diagnostics.keep(compile_effect_templates(file, &entry.miss));
    if let (Some(kind), Some(do_), Some(success), Some(partial), Some(miss)) =
        (&kind, &do_, &success, &partial, &miss)
    {
        let has_action_fields = start_cost.is_some()
            || entry.start.is_some()
            || entry.end.is_some()
            || entry.cooldown_ticks > 0
            || entry.cancellable;
        diagnostics.extend(lint::rule::find_change_with_action_fields(
            &file_text,
            index,
            &entry.id,
            kind,
            has_action_fields,
        ));
        let outcome_lists = [success.as_slice(), partial, miss];
        diagnostics.extend(lint::rule::find_outcome_without_attempt(
            &file_text,
            index,
            &entry.id,
            attempt.as_ref(),
            outcome_lists,
        ));
        diagnostics.extend(lint::rule::find_attempt_without_success(
            &file_text,
            index,
            &entry.id,
            attempt.as_ref(),
            outcome_lists,
        ));
        let own_attempt = attempt
            .as_ref()
            .map(|attempt| (attempt, partial.as_slice()));
        let effect_lists = [do_.as_slice(), success, partial, miss];
        diagnostics.extend(lint::rule::find_broken_partial_band(
            &file_text,
            index,
            &entry.id,
            own_attempt,
            effect_lists,
        ));
    }
    let parts = diagnostics.into_result((kind, do_, success, partial, miss))?;
    let (Some(kind), Some(do_), Some(success), Some(partial), Some(miss)) = parts else {
        unreachable!("a rule with no diagnostic compiled its kind and every effect list");
    };
    let rule = Rule {
        id: scope.build_id(&local_id),
        local_id,
        scope: scope.clone(),
        kind,
        if_,
        lets,
        attempt,
        start_cost,
        end_cost,
        start_counts_as_act: entry
            .start
            .as_ref()
            .and_then(|start| start.counts_as_act)
            .unwrap_or(true),
        end_counts_as_act: entry.end.as_ref().is_some_and(|end| end.counts_as_act),
        cooldown_ticks: entry.cooldown_ticks,
        cancellable: entry.cancellable,
        do_,
        success,
        partial,
        miss,
        file: file.to_string(),
        index,
    };
    let mut refusals = lint::rule::find_misplaced_target(&rule, &entry.id);
    if refusals.is_empty() {
        refusals = lint::rule::find_failing_let_variable(&rule, &entry.id);
    }
    if refusals.is_empty() {
        Ok(rule)
    } else {
        Err(refusals)
    }
}

fn compile_kind(yaml: &WhenYaml, scope: &Scope) -> Result<pack_defs::rule::Kind, String> {
    match yaml {
        WhenYaml::Word(word) if word == "habit" => Ok(pack_defs::rule::Kind::Habit),
        WhenYaml::Word(word) => Err(format!("when '{word}' is not habit")),
        WhenYaml::Map(map) => match (&map.verb_id, &map.change) {
            (Some(verb_id), None) => {
                if verb_id.is_empty() {
                    return Err("verb is empty".to_string());
                }
                if is_built_in(Role::Pc, verb_id) {
                    return Err(format!(
                        "verb '{verb_id}' is a built-in command; give the rule another verb"
                    ));
                }
                let target = match map.target.as_deref() {
                    None | Some("none") => TargetKind::None,
                    Some("actor") => TargetKind::Actor,
                    Some("place") => TargetKind::Place,
                    Some("path") => TargetKind::Path,
                    Some("item") => TargetKind::Item,
                    Some(other) => return Err(format!("target '{other}' is not a target kind")),
                };
                Ok(pack_defs::rule::Kind::Verb {
                    verb_id: verb_id.clone(),
                    target,
                })
            }
            (None, Some(change)) => {
                compile_change_watch(change, scope).map(pack_defs::rule::Kind::Change)
            }
            _ => Err("when needs one of verb or change".to_string()),
        },
    }
}

/// The one watch in `yaml`, with `here` on a place rule read as that place's id.
fn compile_change_watch(yaml: &ChangeYaml, scope: &Scope) -> Result<ChangeWatch, String> {
    let watched_ids = [
        &yaml.arrive_place_id,
        &yaml.leave_place_id,
        &yaml.meter_id,
        &yaml.flag_id,
        &yaml.item_id,
    ];
    if watched_ids.into_iter().flatten().count() > 1 {
        return Err("a change watches only one of arrive, leave, meter, flag, or item".to_string());
    }
    let here_id = match scope {
        Scope::Place(id) => Some(id.as_str()),
        _ => None,
    };
    let subject = match yaml.subject.as_deref() {
        None | Some("any") => pack_defs::grammar::Subject::Any,
        Some("pc") => pack_defs::grammar::Subject::Pc,
        Some("npc") => pack_defs::grammar::Subject::Npc,
        Some(actor_id) => pack_defs::grammar::Subject::Id(actor_id.to_string()),
    };
    if let Some(place_id) = &yaml.arrive_place_id {
        let place_id = here_id.filter(|_| place_id == "here").unwrap_or(place_id);
        return Ok(ChangeWatch::Arrive {
            place_id: place_id.to_string(),
            subject,
        });
    }
    if let Some(place_id) = &yaml.leave_place_id {
        let place_id = here_id.filter(|_| place_id == "here").unwrap_or(place_id);
        return Ok(ChangeWatch::Leave {
            place_id: place_id.to_string(),
            subject,
        });
    }
    if let Some(id) = &yaml.meter_id {
        let crosses = yaml
            .crosses
            .as_deref()
            .ok_or_else(|| "a meter change needs crosses".to_string())?;
        let (op, bound) = parse_crosses(crosses)?;
        return Ok(ChangeWatch::Meter {
            id: id.clone(),
            op,
            bound,
        });
    }
    if let Some(id) = &yaml.flag_id {
        let becomes = yaml
            .becomes
            .ok_or_else(|| "a flag change needs becomes".to_string())?;
        return Ok(ChangeWatch::Flag {
            id: id.clone(),
            becomes,
        });
    }
    if let Some(id) = &yaml.item_id {
        let gained = match (yaml.gained, yaml.lost) {
            (Some(true), _) => true,
            (_, Some(true)) => false,
            _ => return Err("an item change needs gained or lost".to_string()),
        };
        return Ok(ChangeWatch::Item {
            id: id.clone(),
            gained,
        });
    }
    Err("a change needs arrive, leave, meter, flag, or item".to_string())
}

fn compile_conds(yaml: &IfYaml) -> Result<Vec<Cond>, CompileError> {
    match yaml {
        IfYaml::List(list) => list.iter().map(compile_cond).collect(),
        IfYaml::One(one) => Ok(vec![compile_cond(one)?]),
    }
}

pub(in crate::loader) fn compile_cond(yaml: &CondYaml) -> Result<Cond, CompileError> {
    Ok(match yaml {
        CondYaml::HasItem(item) => Cond::HasItem {
            subject: parse_actor(&item.subject)?,
            id: item.id.clone(),
            count: (item.count.as_ref()).map_or(Ok(Expr::Num(1)), compile_expr_without_dice)?,
        },
        CondYaml::Meter(meter) => Cond::Meter {
            of: parse_object(&meter.of)?,
            id: meter.id.clone(),
            op: parse_op(&meter.op)?,
            value: compile_expr_without_dice(&meter.value)?,
        },
        CondYaml::Flag(flag) => Cond::Flag {
            of: parse_object(&flag.of)?,
            id: flag.id.clone(),
            is: flag.is_,
        },
        CondYaml::At(at) => Cond::At {
            subject: parse_actor(&at.subject)?,
            place_id: at.place_id.clone(),
        },
        CondYaml::Cycle(cycle) => {
            let from = compile_expr_without_dice(&cycle.from)?;
            let to = compile_expr_without_dice(&cycle.to)?;
            if from.eval_constant().is_some() && from.eval_constant() == to.eval_constant() {
                return Err("cycle needs from and to that differ".into());
            }
            Cond::Cycle {
                id: cycle.id.clone(),
                from,
                to,
            }
        }
        CondYaml::Players(players) => Cond::Players {
            op: parse_op(&players.op)?,
            value: compile_expr_without_dice(&players.value)?,
        },
        CondYaml::NoteExists(id) => Cond::NoteExists(id.clone()),
        CondYaml::Equipped(equipment) => Cond::Equipped {
            subject: parse_actor(&equipment.subject)?,
            id: equipment.id.clone(),
        },
        CondYaml::All(all) => Cond::All(all.iter().map(compile_cond).collect::<Result<_, _>>()?),
        CondYaml::Any(any) => Cond::Any(any.iter().map(compile_cond).collect::<Result<_, _>>()?),
        CondYaml::Not(not) => Cond::Not(Box::new(compile_cond(not)?)),
    })
}

pub(in crate::loader) fn compile_cost(yaml: &CostYaml) -> Result<Cost, CompileError> {
    Ok(Cost {
        ticks: (yaml.ticks.as_ref()).map_or(Ok(Expr::Num(0)), compile_expr_without_dice)?,
        meters: compile_counts(&yaml.meters)?,
        items: compile_counts(&yaml.items)?,
    })
}

fn compile_counts(yaml: &CountsYaml) -> Result<Vec<(String, Expr)>, CompileError> {
    (yaml.iter())
        .map(|(key, n)| Ok((key.clone(), compile_expr_without_dice(n)?)))
        .collect()
}

fn compile_attempt(
    total: &Spanned<ExprYaml>,
    success_at: &Spanned<ExprYaml>,
    partial_at: Option<&Spanned<ExprYaml>>,
) -> Result<pack_defs::rule::Attempt, CompileError> {
    Ok(pack_defs::rule::Attempt {
        total: compile_expr(total)?,
        success_at: compile_expr(success_at)?,
        partial_at: partial_at.map(compile_expr).transpose()?,
    })
}

/// A number in a cond or a cost, refused on its line when it rolls dice.
fn compile_expr_without_dice(yaml: &Spanned<ExprYaml>) -> Result<Expr, CompileError> {
    let expr = compile_expr(yaml)?;
    if expr.needs_dice() {
        return Err(CompileError {
            message: "a condition or a cost cannot roll dice".into(),
            file_location: build_file_location(yaml),
        });
    }
    Ok(expr)
}

/// One `let:` id and its number. An id no number could read back is refused on its line.
fn compile_let(id: &str, number: &Spanned<ExprYaml>) -> Result<(String, Expr), CompileError> {
    if !expr::is_let_id(id) {
        return Err(CompileError {
            message: format!(
                "let: id '{id}' is not a word a number can read; use letters, digits and _, \
                 not starting with a digit, and not an entity word or min, max, high or low"
            ),
            file_location: build_file_location(number),
        });
    }
    Ok((id.to_string(), compile_expr(number)?))
}

fn compile_expr(yaml: &Spanned<ExprYaml>) -> Result<Expr, CompileError> {
    let file_location = build_file_location(yaml);
    match &yaml.value {
        ExprYaml::Literal(n) => Ok(Expr::Num(*n)),
        ExprYaml::Text(text) => {
            let mut expr = Expr::parse(text).map_err(|message| CompileError {
                message,
                file_location,
            })?;
            if let Some(FileLocation { line, column }) = file_location {
                expr::stamp_file_locations(&mut expr, line, column);
            }
            Ok(expr)
        }
    }
}

fn compile_effect_templates(
    file: &str,
    list: &[EffectYaml],
) -> Result<Vec<EffectTemplate>, Vec<Diagnostic>> {
    let file_text = FileText::without_text(file);
    let mut diagnostics = Diagnostics::default();
    let templates = (list.iter())
        .filter_map(|yaml| match compile_effect_template(yaml) {
            Ok(template) => Some(template),
            Err(error) => {
                diagnostics.push(file_text.refuse_error("", error));
                None
            }
        })
        .collect();
    diagnostics.into_result(templates)
}

fn compile_effect_template(yaml: &EffectYaml) -> Result<EffectTemplate, CompileError> {
    Ok(match yaml {
        EffectYaml::Meter(meter) if meter.add.is_some() == meter.set.is_some() => {
            return Err("a meter effect needs add or set, not both".into());
        }
        EffectYaml::Meter(meter) => EffectTemplate::Meter {
            of: parse_object(&meter.of)?,
            id: meter.id.clone(),
            add: meter.add.as_ref().map(compile_expr).transpose()?,
            set: meter.set.as_ref().map(compile_expr).transpose()?,
        },
        EffectYaml::Flag(flag) => {
            check_flag_id(&flag.id)?;
            EffectTemplate::Flag {
                of: parse_object(&flag.of)?,
                id: flag.id.clone(),
                value: flag.value,
            }
        }
        EffectYaml::Modifier(modifier) => {
            let ticks = compile_expr(&modifier.ticks)?;
            if ticks.eval_constant().is_some_and(|ticks| ticks < 1) {
                return Err(
                    "a modifier effect has ticks below 1, so set ticks to 1 or more".into(),
                );
            }
            EffectTemplate::Modifier {
                to: parse_actor(&modifier.to)?,
                id: modifier.id.clone(),
                add: compile_expr(&modifier.add)?,
                ticks,
            }
        }
        EffectYaml::Move(move_effect) => EffectTemplate::Move {
            to: match (&move_effect.to, &move_effect.via) {
                (Some(word), None) if word == "target" => MoveDestination::Target,
                (Some(place_id), None) => MoveDestination::Place(place_id.clone()),
                (None, Some(via)) => MoveDestination::Via(via.clone()),
                _ => return Err("move needs to or via".into()),
            },
            teleport: move_effect.teleport,
        },
        EffectYaml::Note(note) => {
            check_note(note)?;
            EffectTemplate::Note {
                id: note.id.clone(),
                to_ids: note.to_ids.clone(),
                place_id: note.place_id.clone(),
                text: note.text.clone(),
            }
        }
        EffectYaml::Show(show) => EffectTemplate::Show {
            to: match show.to.as_deref() {
                Some("here") => ShowAudience::Here,
                Some("self") => ShowAudience::Self_,
                Some(actor_id) => ShowAudience::Actors(vec![actor_id.into()]),
                None => ShowAudience::Present,
            },
            text: show.text.clone(),
        },
        EffectYaml::Memory(memory) => EffectTemplate::Memory {
            to: parse_actor(&memory.to)?,
            text: memory.text.clone(),
        },
        EffectYaml::Item(item) => EffectTemplate::Item {
            of: parse_object(&item.of)?,
            id: item.id.clone(),
            add: compile_expr(&item.add)?,
            max: item.max.as_ref().map(compile_expr).transpose()?,
        },
        EffectYaml::Equip(equipment) => EffectTemplate::Equip {
            subject: parse_actor(&equipment.subject)?,
            id: equipment.id.clone(),
        },
        EffectYaml::Unequip(equipment) => EffectTemplate::Unequip {
            subject: parse_actor(&equipment.subject)?,
            id: equipment.id.clone(),
        },
        EffectYaml::Attempt(nested) => {
            let collect_templates = |list: &[EffectYaml]| {
                list.iter()
                    .map(compile_effect_template)
                    .collect::<Result<Vec<_>, _>>()
            };
            EffectTemplate::Attempt {
                by: match &nested.by {
                    Some(by) => parse_actor(by)?,
                    None => pack_defs::grammar::Actor::Self_,
                },
                attempt: compile_attempt(
                    &nested.total,
                    &nested.success_at,
                    nested.partial_at.as_ref(),
                )?,
                success: collect_templates(&nested.success)?,
                partial: collect_templates(&nested.partial)?,
                miss: collect_templates(&nested.miss)?,
            }
        }
    })
}

/// Refuses `busy`, which names an actor's action state in change keys, as a flag id.
pub(in crate::loader) fn check_flag_id(flag_id: &str) -> Result<(), CompileError> {
    if flag_id == component::Act::BUSY {
        return Err(format!("flag id {flag_id} is not a flag").into());
    }
    Ok(())
}

/// Refuses a note with no id, no text or nobody in `to`.
pub(in crate::loader) fn check_note(note: &NoteYaml) -> Result<(), CompileError> {
    if note.id.is_empty() || note.text.is_empty() || note.to_ids.is_empty() {
        return Err("a note needs id, text, and to".into());
    }
    Ok(())
}

fn parse_object(yaml: &Spanned<String>) -> Result<pack_defs::grammar::Object, CompileError> {
    pack_defs::grammar::Object::parse(&yaml.value).map_err(|message| CompileError {
        message,
        file_location: build_file_location(yaml),
    })
}

/// The actor a slot that needs one names, refused on the word's line when it is another entity.
fn parse_actor(yaml: &Spanned<String>) -> Result<pack_defs::grammar::Actor, CompileError> {
    pack_defs::grammar::Actor::parse(&yaml.value).map_err(|message| CompileError {
        message,
        file_location: build_file_location(yaml),
    })
}

fn parse_op(word: &str) -> Result<pack_defs::cond::Op, String> {
    pack_defs::cond::Op::parse(word)
        .ok_or_else(|| format!("op '{word}' is not <, <=, ==, >=, or >"))
}

fn parse_crosses(text: &str) -> Result<(pack_defs::cond::Op, i64), String> {
    let text = text.trim();
    let split = text.find(|ch| !matches!(ch, '<' | '=' | '>'));
    let (op, bound) = text.split_at(split.unwrap_or(text.len()));
    pack_defs::cond::Op::parse(op)
        .zip(bound.trim().parse::<i64>().ok())
        .ok_or_else(|| format!("crosses '{text}' needs an operator and a number"))
}
