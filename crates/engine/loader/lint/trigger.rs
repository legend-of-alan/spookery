//! Which change rules set each other's watched values, and who their shows and notes address.

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::rule::{
    ChangeWatch, EffectTemplate, MoveDestination, Rule, ShowAudience,
};
use crate::game::pack_defs::PackDefs;
use crate::rules::travel::exit;
use crate::Reason;

/// Change rules that set each other's watched values.
pub(super) fn find_cycles(defs: &PackDefs) -> Vec<Diagnostic> {
    let rules: Vec<&Rule> = defs
        .rules
        .iter()
        .filter(|rule| matches!(rule.kind, pack_defs::rule::Kind::Change(_)))
        .collect();
    let written: Vec<Vec<EffectWrite>> = rules
        .iter()
        .map(|rule| {
            let mut writes = Vec::new();
            rule.visit_templates(|effect| push_writes(defs, effect, &mut writes));
            writes
        })
        .collect();
    let mut next = vec![Vec::new(); rules.len()];
    for (from, writes) in written.iter().enumerate() {
        for (to, rule) in rules.iter().enumerate() {
            if from == to {
                continue;
            }
            let pack_defs::rule::Kind::Change(watch) = &rule.kind else {
                continue;
            };
            if writes.iter().any(|write| sets_watch(watch, write)) {
                next[from].push(to);
            }
        }
    }
    let mut in_cycle = vec![false; rules.len()];
    mark_cycles(&next, &mut in_cycle);
    rules
        .iter()
        .enumerate()
        .filter(|(index, _)| in_cycle[*index])
        .map(|(_, rule)| {
            Diagnostic::warning(
                &rule.file,
                &format!("rule '{}' is in a trigger cycle", rule.local_id),
                "stop one rule in the cycle from setting the next watched value",
            )
            .at_key_path(format!("rules[{}]", rule.index))
        })
        .collect()
}

/// Show and note on a change rule that address an audience wider than its recipients.
pub(super) fn find_leaks(defs: &PackDefs) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in defs.rules.iter() {
        let pack_defs::rule::Kind::Change(watch) = &rule.kind else {
            continue;
        };
        let recipients = classify_recipients(defs, watch);
        let mut leak = false;
        rule.visit_templates(|effect| {
            leak |= classify_audience(effect)
                .is_some_and(|audience| is_too_wide(&recipients, &audience));
        });
        if !leak {
            continue;
        }
        diagnostics.push(
            Diagnostic::error(
                &rule.file,
                Reason::TriggerLeak,
                &format!(
                    "rule '{}' leaks a change to a viewer who cannot see it",
                    rule.local_id
                ),
                "address that output to self, or to here when the place can see the change",
            )
            .at_key_path(format!("rules[{}]", rule.index)),
        );
    }
    diagnostics
}

/// A value an effect writes, as a change watch matches it.
#[derive(Clone)]
enum EffectWrite {
    Flag { id: String, value: bool },
    Meter(String),
    Item { id: String, gained: bool },
    Arrive(String),
}

/// Who a show or note addresses: the subject, the place, or anyone else it names.
enum Audience {
    Subject,
    Place,
    Others,
}

/// Who gets a watched change: its place or the whole world. A meter or flag change on a watch
/// counts as the place's, because a rule that shows it is the pack choosing to show text to the
/// place. A world change has no place, so the pack shows text to whoever it names.
enum Recipients {
    Place,
    World,
}

fn push_writes(defs: &PackDefs, effect: &EffectTemplate, writes: &mut Vec<EffectWrite>) {
    match effect {
        EffectTemplate::Modifier { id, .. } => {
            if let Some(def) = defs.modifiers.get(id) {
                writes.push(EffectWrite::Meter(def.meter_id.clone()));
            }
        }
        EffectTemplate::Flag { id, value, .. } => {
            writes.push(EffectWrite::Flag {
                id: id.clone(),
                value: *value,
            });
        }
        EffectTemplate::Meter { id, .. } => writes.push(EffectWrite::Meter(id.clone())),
        EffectTemplate::Item { id, add, .. } => {
            let constant_sign = add.eval_constant().map(i64::signum);
            for (gained, sign) in [(true, 1), (false, -1)] {
                if constant_sign.is_none_or(|known_sign| known_sign == sign) {
                    writes.push(EffectWrite::Item {
                        id: id.clone(),
                        gained,
                    });
                }
            }
        }
        EffectTemplate::Move {
            to: MoveDestination::Place(place_id),
            ..
        } => writes.push(EffectWrite::Arrive(place_id.clone())),
        _ => {}
    }
}

fn sets_watch(watch: &ChangeWatch, write: &EffectWrite) -> bool {
    match (watch, write) {
        (ChangeWatch::Flag { id, becomes }, EffectWrite::Flag { id: written, value }) => {
            id == written && becomes == value
        }
        (ChangeWatch::Meter { id, .. }, EffectWrite::Meter(written)) => id == written,
        (
            ChangeWatch::Item { id, gained },
            EffectWrite::Item {
                id: written,
                gained: written_gained,
            },
        ) => id == written && gained == written_gained,
        (ChangeWatch::Arrive { place_id, .. }, EffectWrite::Arrive(written)) => place_id == written,
        _ => false,
    }
}

fn classify_recipients(defs: &PackDefs, watch: &ChangeWatch) -> Recipients {
    if watches_world(defs, watch) && !watches_actor(defs, watch) {
        Recipients::World
    } else {
        Recipients::Place
    }
}

fn classify_audience(effect: &EffectTemplate) -> Option<Audience> {
    match effect {
        EffectTemplate::Show { to, .. } => Some(match to {
            ShowAudience::Self_ => Audience::Subject,
            ShowAudience::Here => Audience::Place,
            ShowAudience::Actors(_) | ShowAudience::Present => Audience::Others,
        }),
        EffectTemplate::Note { .. } => Some(Audience::Others),
        _ => None,
    }
}

/// Whether the rule addresses an audience wider than the change's recipients.
fn is_too_wide(recipients: &Recipients, audience: &Audience) -> bool {
    match recipients {
        Recipients::Place => !matches!(audience, Audience::Subject | Audience::Place),
        Recipients::World => false,
    }
}

/// Whether `watch` can match a change no actor holds, which has no subject: a meter the world,
/// a place or a story carries, or a flag some rule sets on the world, a place, a story or an
/// exit.
fn watches_world(defs: &PackDefs, watch: &ChangeWatch) -> bool {
    match watch {
        ChangeWatch::Meter { id, .. } => {
            defs.world_meters.contains_key(id)
                || defs.meters.get(id).is_some_and(|def| !def.is_on_actor())
        }
        ChangeWatch::Flag { id, .. } => {
            (id == exit::OPEN_FLAG_ID
                && defs.paths.iter().any(pack_defs::path::Def::is_conditional))
                || super::find_flag_objects(defs, id)
                    .any(|of| !matches!(of, pack_defs::grammar::Object::Actor(_)))
        }
        _ => false,
    }
}

/// Whether an actor may also hold the meter or flag `watch` names, so the watch can match an
/// actor's change as well as the world's.
fn watches_actor(defs: &PackDefs, watch: &ChangeWatch) -> bool {
    match watch {
        ChangeWatch::Meter { id, .. } => defs
            .meters
            .get(id)
            .is_some_and(pack_defs::meter::Def::is_on_actor),
        ChangeWatch::Flag { id, .. } => super::find_flag_objects(defs, id)
            .any(|of| matches!(of, pack_defs::grammar::Object::Actor(_))),
        _ => false,
    }
}

/// A change rule on a world change runs once, for no one, so it has no `self` and no `here`.
/// Every other rule has a subject, so its `show` names who sees it.
pub(super) fn find_world_change_subjects(defs: &PackDefs) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in defs.rules.iter() {
        let on_world = matches!(
            &rule.kind,
            pack_defs::rule::Kind::Change(watch) if watches_world(defs, watch)
        );
        let (message, hint) = if on_world && needs_subject(rule) {
            (
                "watches a world change, which has no self and no here",
                "name the actor, or world",
            )
        } else if !on_world && shows_to_present(rule) {
            (
                "has a show with no to",
                "add to: self, here, or an actor id",
            )
        } else {
            continue;
        };
        diagnostics.push(
            Diagnostic::schema_error(
                &rule.file,
                &format!("rule '{}' {message}", rule.local_id),
                hint,
            )
            .at_key_path(format!("rules[{}]", rule.index)),
        );
    }
    diagnostics
}

fn shows_to_present(rule: &Rule) -> bool {
    let mut is_found = false;
    rule.visit_templates(|effect| {
        is_found |= matches!(
            effect,
            EffectTemplate::Show {
                to: ShowAudience::Present,
                ..
            }
        );
    });
    is_found
}

/// Whether `rule` needs a subject: `self` or `here` named as `of`, `subject`, `to`, a nested
/// attempt's `by` or a show's `to`, or read by a number; a `move` effect, which moves the
/// subject; or an attempt, which is the subject's.
fn needs_subject(rule: &Rule) -> bool {
    let mut is_needed = rule.attempt.is_some();
    rule.visit_templates(|effect| match effect {
        EffectTemplate::Show { to, .. } => {
            is_needed |= matches!(to, ShowAudience::Self_ | ShowAudience::Here);
        }
        EffectTemplate::Move { .. } => is_needed = true,
        _ => {}
    });
    let self_or_here = [
        pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Self_),
        pack_defs::grammar::Object::Here,
    ];
    let mentions = rule.collect_mentions();
    let mut entities = mentions.entities.iter().chain(&mentions.expr_entities);
    is_needed || entities.any(|object| self_or_here.contains(object))
}

fn mark_cycles(next: &[Vec<usize>], in_cycle: &mut [bool]) {
    let mut color = vec![0u8; next.len()];
    let mut stack = Vec::new();
    for start in 0..next.len() {
        if color[start] == 0 {
            walk_cycle(start, next, &mut color, &mut stack, in_cycle);
        }
    }
}

fn walk_cycle(
    node: usize,
    next: &[Vec<usize>],
    color: &mut [u8],
    stack: &mut Vec<usize>,
    in_cycle: &mut [bool],
) {
    color[node] = 1;
    stack.push(node);
    for &to in &next[node] {
        if color[to] == 1 {
            if let Some(at) = stack.iter().position(|item| *item == to) {
                for item in &stack[at..] {
                    in_cycle[*item] = true;
                }
            }
        } else if color[to] == 0 {
            walk_cycle(to, next, color, stack, in_cycle);
        }
    }
    stack.pop();
    color[node] = 2;
}
