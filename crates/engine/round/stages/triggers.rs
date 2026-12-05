//! The net changes since the last take, and the change rules they fire, edge-triggered, to a
//! fixpoint, after each start and each end lands.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

use crate::game::change::{self, Change};
use crate::game::ecs::{self, Component as _};
use crate::game::entity::component::{self, Flag, Item, Meter, Modifier, Position};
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
use crate::rules::meter;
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
        let changes = take_changes(round.defs, &mut round.world);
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

/// The changes since the last take, one per key from its first value to its last, less the
/// keys that came back to where they were, in key order. A meter reads as rules read it, at the
/// last take and now, so a modifier's write also changes the meter it adds to. The counted keys
/// stay.
pub(crate) fn take_changes(defs: &PackDefs, world: &mut ecs::Writer<'_, Save>) -> Vec<Change> {
    let mut net = BTreeMap::new();
    let mut replaced_meters: BTreeMap<_, Option<Option<Meter>>> = BTreeMap::new();
    let mut replaced_modifiers = BTreeMap::new();
    for report in world.take_reports() {
        match report {
            change::Report::Change(change) => match net.entry(change.key.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(change);
                }
                Entry::Occupied(mut entry) => entry.get_mut().after = change.after,
            },
            change::Report::Meter(key, row) => {
                replaced_meters.entry(key).or_default().get_or_insert(row);
            }
            change::Report::Modifier(key, previous) => {
                replaced_modifiers.entry(key).or_insert(previous);
            }
            change::Report::Memory(_) => {}
        }
    }
    for (modifier_key, previous) in &replaced_modifiers {
        let entity_id = &modifier_key.entity_id;
        let entry_id = modifier_key.entry_id.as_deref().unwrap_or_default();
        let current = world.reader().get::<Modifier>(entity_id).get(entry_id);
        if let Some(modifier) = previous.as_ref().or(current) {
            let meter_key = change::Key::new(Meter::ID, entity_id, Some(&modifier.meter_id));
            replaced_meters.entry(meter_key).or_default();
        }
        let build_value =
            |modifier: Option<&Modifier>| modifier.map(component::modifier::build_change_value);
        let (before, after) = (build_value(previous.as_ref()), build_value(current));
        net.insert(
            modifier_key.clone(),
            Change::new(modifier_key.clone(), before, after),
        );
    }
    for (key, row) in replaced_meters {
        let change = build_meter_change(defs, world, key.clone(), row, &replaced_modifiers);
        net.insert(key, change);
    }
    let changed = net
        .into_values()
        .filter(|change| change.before != change.after);
    changed.collect()
}

/// Meter `key`'s change as rules read it. Before, from `previous_row` where a write handed it over
/// and from the meter as it is where none did, plus the actor's modifiers as they were at the last
/// take: the ones on it now, with each in `replaced_modifiers` put back. After, as it is now.
fn build_meter_change(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    key: change::Key,
    previous_row: Option<Option<Meter>>,
    replaced_modifiers: &BTreeMap<change::Key, Option<Modifier>>,
) -> Change {
    let (entity_id, meter_id) = (&key.entity_id, key.entry_id.as_deref().unwrap_or_default());
    let Ok((def, current)) = meter::read_with_def(defs, world, entity_id, meter_id) else {
        return Change::new(key, None, None);
    };
    let modifiers_now = world.reader().get::<Modifier>(entity_id);
    let mut modifiers_before: BTreeMap<_, _> = modifiers_now.iter().collect();
    for (modifier_key, previous) in replaced_modifiers {
        if modifier_key.entity_id != *entity_id {
            continue;
        }
        let entry_id = modifier_key.entry_id.as_deref().unwrap_or_default();
        match previous {
            Some(previous) => modifiers_before.insert(entry_id, previous),
            None => modifiers_before.remove(entry_id),
        };
    }
    let previous_sum = component::modifier::sum(modifiers_before.into_values(), meter_id);
    let previous_meter = previous_row.unwrap_or(Some(current));
    let before = previous_meter.and_then(|meter| {
        let value = previous_sum.and_then(|sum| meter::compute_value(def, &meter, sum));
        value.ok().map(ChangeValue::Number)
    });
    let after = meter::read_value(defs, world, entity_id, meter_id).ok();
    Change::new(key, before, after.map(ChangeValue::Number))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::modifier;
    use crate::testing;

    #[test]
    fn a_meter_that_comes_back_inside_one_take_is_not_taken_and_stays_counted() {
        let (mut defs, save) = testing::load_docks();
        let fatigue = pack_defs::modifier::Def {
            meter_id: "rest".to_string(),
            max_stacks: 1,
            hidden: false,
        };
        defs.modifiers.insert("fatigue".to_string(), fatigue);
        let mut world = ecs::World::new(save);
        let mut world = world.writer();
        world.open_round(defs.budget.max_state_keys_mutated);
        let mira = ActorId::from("mira");
        let entity_id = entity::Id::Actor(mira.clone());
        for delta in [-1, 1] {
            let shifted = meter::shift(&defs, &mut world, &entity_id, "rest", delta);
            shifted.expect("rest moves");
        }
        let read_rest =
            |world: &ecs::World<Save>| meter::read_value(&defs, world, &entity_id, "rest");
        assert_eq!(read_rest(&world), Ok(3));
        let changes = take_changes(&defs, &mut world);
        assert_eq!(changes, [], "the key that came back is dropped");
        assert_eq!(world.read_key_count(), 1, "and still counted");
        modifier::apply(&defs, &mut world, &mira, "fatigue", -2, 99).unwrap();
        assert_eq!(read_rest(&world), Ok(1));
        let removed = (world.get_mut::<Modifier>(&entity_id)).set("fatigue", None);
        removed.unwrap();
        let changes = take_changes(&defs, &mut world);
        assert_eq!(changes, [], "the meter and the modifier are dropped");
        assert_eq!(
            world.read_key_count(),
            2,
            "the meter's key was counted already; the modifier's key is new"
        );
    }
}
