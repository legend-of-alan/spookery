//! Change rules, edge-triggered, to a fixpoint, after each start and each end lands.

use crate::game::change::Change;
use crate::game::ecs::{self, Component as _};
use crate::game::entity::component::{self, Flag, Item, Meter, Position};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::rule::{ChangeWatch, Rule};
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::intent::Intent;
use crate::rules::cond;
use crate::rules::context::Context;
use crate::rules::expansion::{self, Cause};
use crate::rules::gate;
use crate::rules::net_change;
use crate::store::journal::line::Step;
use spookery_protocol::ChangeValue;

use crate::round;
use crate::round::stages::start;

/// One trigger pass: fire the change rules the changes since the last pass match, and again on
/// what they write, at most `max_trigger_depth` times. Every change record goes on the ledger.
pub(crate) fn run(round: &mut round::Round<'_>) {
    let max_depth = round.defs.budget.max_trigger_depth;
    let rules = list_change_rules(round.defs, round.world.reader());
    let mut depth = 0u64;
    loop {
        let changes = net_change::take(round.defs, &mut round.world);
        if changes.is_empty() {
            break;
        }
        round.ledger.changes.extend(changes.iter().cloned());
        let matched_triggers = match_rules(&round.world, &rules, &changes);
        if matched_triggers.is_empty() {
            break;
        }
        if depth >= max_depth {
            round.ledger.extra_steps.push(Step::TriggerDepth);
            break;
        }
        depth += 1;
        for trigger in matched_triggers {
            let subject_id = trigger.subject_id.as_ref();
            fire(round, trigger.rule, subject_id);
        }
    }
}

/// One change rule to fire, and the actor it fires for. A world change has none.
struct Trigger<'d> {
    rule: &'d Rule,
    subject_id: Option<ActorId>,
}

/// The change rules that apply, in the order they fire.
fn list_change_rules<'d>(defs: &'d PackDefs, reader: ecs::Reader<'_, Save>) -> Vec<&'d Rule> {
    let mut rules: Vec<&Rule> = defs
        .rules
        .iter()
        .filter(|rule| rule.scope.exists(reader))
        .filter(|rule| matches!(rule.kind, pack_defs::rule::Kind::Change(_)))
        .collect();
    rules.sort_by(|left, right| {
        left.scope
            .rank()
            .cmp(&right.scope.rank())
            .then(left.file.cmp(&right.file))
            .then(left.index.cmp(&right.index))
    });
    rules
}

/// Which rules a batch of changes triggers, and for whom.
fn match_rules<'d>(
    world: &ecs::World<Save>,
    rules: &[&'d Rule],
    changes: &[Change],
) -> Vec<Trigger<'d>> {
    let mut matched_triggers = Vec::new();
    for &rule in rules {
        let pack_defs::rule::Kind::Change(watch) = &rule.kind else {
            continue;
        };
        let mut subject_ids = Vec::new();
        for change in changes {
            if !matches_watch(world, watch, change) {
                continue;
            }
            let subject_id = match &change.key.entity_id {
                entity::Id::Actor(actor_id) => Some(actor_id.clone()),
                _ => None,
            };
            if !subject_ids.contains(&subject_id) {
                subject_ids.push(subject_id);
            }
        }
        subject_ids.sort();
        for subject_id in subject_ids {
            matched_triggers.push(Trigger { rule, subject_id });
        }
    }
    matched_triggers
}

/// Run a change rule for `subject_id`, or for no one on a world change, when its `if` holds. A
/// refusal is journaled and told to nobody.
fn fire(round: &mut round::Round<'_>, rule: &Rule, subject_id: Option<&ActorId>) {
    let subject_entity_id = subject_id.cloned().map(entity::Id::Actor);
    if subject_entity_id.is_some_and(|entity_id| !round.world.reader().contains(&entity_id)) {
        return;
    }
    let intent = Intent::trigger(round.world.round_index, subject_id, &rule.id);
    let context = Context::new(round.defs, &round.world, round.presence, &intent);
    if cond::eval_all(&context, &rule.if_).is_err() {
        return;
    }
    let ledger = &mut round.ledger;
    let mut roller = round.dice.build_roller(ledger, &rule.id, subject_id);
    match expansion::expand(&context, rule, Cause::Trigger, &mut roller) {
        Ok(expansion) => {
            start::land(round, &intent, rule, expansion);
        }
        Err(reason) => round
            .ledger
            .refusals
            .push(gate::Refusal::new(&intent, reason)),
    }
}

fn matches_watch(world: &ecs::World<Save>, watch: &ChangeWatch, change: &Change) -> bool {
    let changed = &change.key;
    let (before, after) = (change.before.as_ref(), change.after.as_ref());
    match (watch, changed.component_id, &changed.entity_id) {
        (ChangeWatch::Arrive { place_id, subject }, Position::ID, entity::Id::Actor(actor_id)) => {
            before.and_then(ChangeValue::as_text) != Some(place_id.as_str())
                && after.and_then(ChangeValue::as_text) == Some(place_id.as_str())
                && matches_subject(world, subject, actor_id)
        }
        (ChangeWatch::Leave { place_id, subject }, Position::ID, entity::Id::Actor(actor_id)) => {
            before.and_then(ChangeValue::as_text) == Some(place_id.as_str())
                && after.and_then(ChangeValue::as_text) != Some(place_id.as_str())
                && matches_subject(world, subject, actor_id)
        }
        (ChangeWatch::Meter { id, op, bound }, Meter::ID, _)
            if changed.entry_id.as_ref() == Some(id) =>
        {
            crosses(before, after, *op, *bound)
        }
        (ChangeWatch::Flag { id, becomes }, Flag::ID, _)
            if changed.entry_id.as_ref() == Some(id) =>
        {
            flips(before, after, *becomes)
        }
        (ChangeWatch::Item { id, gained }, Item::ID, entity::Id::Actor(_))
            if changed.entry_id.as_ref() == Some(id) =>
        {
            match (as_number(before), as_number(after)) {
                (Some(before), Some(after)) if *gained => after > before,
                (Some(before), Some(after)) => after < before,
                _ => false,
            }
        }
        _ => false,
    }
}

/// Whether a flag change went from `!becomes` to `becomes`.
fn flips(before: Option<&ChangeValue>, after: Option<&ChangeValue>, becomes: bool) -> bool {
    before == Some(&ChangeValue::Bool(!becomes)) && after == Some(&ChangeValue::Bool(becomes))
}

fn matches_subject(
    world: &ecs::World<Save>,
    subject: &pack_defs::grammar::Subject,
    actor_id: &ActorId,
) -> bool {
    let entity_id = entity::Id::Actor(actor_id.clone());
    let Some(control_type) = (world.reader().get::<component::ControlType>(&entity_id)).get()
    else {
        return false;
    };
    match subject {
        pack_defs::grammar::Subject::Any => true,
        pack_defs::grammar::Subject::Pc => control_type == component::ControlType::Pc,
        pack_defs::grammar::Subject::Npc => control_type == component::ControlType::Npc,
        pack_defs::grammar::Subject::Id(expected_id) => expected_id == actor_id.as_str(),
    }
}

fn crosses(
    before: Option<&ChangeValue>,
    after: Option<&ChangeValue>,
    op: pack_defs::cond::Op,
    bound: i64,
) -> bool {
    let (Some(before), Some(after)) = (as_number(before), as_number(after)) else {
        return false;
    };
    !op.holds(before, bound) && op.holds(after, bound)
}

/// A side of a change as a number: a meter's reading or an item's count.
fn as_number(value: Option<&ChangeValue>) -> Option<i64> {
    value?.as_number()
}
