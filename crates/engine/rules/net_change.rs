//! The net change each key's writes make, with meters as rules read them.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

use crate::game::change::{self, Change};
use crate::game::ecs;
use crate::game::entity::component::Meter;
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::rules::meter::{self, modifier};
use crate::Reason;
use spookery_protocol::ChangeValue;

/// The changes since the last take, one per key from its first value to its last, less the
/// keys that came back to where they were, in key order. A meter reads as rules read it,
/// before its first write since the last take and now. The counted keys stay.
pub(crate) fn take(defs: &PackDefs, world: &mut ecs::Writer<'_, Save>) -> Vec<Change> {
    let mut net = BTreeMap::new();
    let mut meters_before: BTreeMap<_, (Option<Option<Meter>>, Option<_>)> = BTreeMap::new();
    for report in world.take_reports() {
        match report {
            change::Report::Change(change) => match net.entry(change.key.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(change);
                }
                Entry::Occupied(mut entry) => entry.get_mut().after = change.after,
            },
            change::Report::Meter(key, row) => {
                (meters_before.entry(key).or_default().0).get_or_insert(row);
            }
            change::Report::Modifiers(key, sum) => {
                (meters_before.entry(key).or_default().1).get_or_insert(sum);
            }
            change::Report::Memory(_) => {}
        }
    }
    for (key, (row, sum)) in meters_before {
        let change = build_meter_change(defs, world, key.clone(), row, sum);
        net.insert(key, change);
    }
    let changed = net
        .into_values()
        .filter(|change| change.before != change.after);
    changed.collect()
}

/// Meter `key`'s change as rules read it: before, from `previous_row` and `previous_sum` where a
/// write handed them over and from the meter as it is where none did; and as it is now.
fn build_meter_change(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    key: change::Key,
    previous_row: Option<Option<Meter>>,
    previous_sum: Option<Result<i64, Reason>>,
) -> Change {
    let (entity_id, meter_id) = (&key.entity_id, key.entry_id.as_deref().unwrap_or_default());
    let Ok((def, current)) = meter::read_with_def(defs, world, entity_id, meter_id) else {
        return Change::new(key, None, None);
    };
    let previous_meter = previous_row.unwrap_or(Some(current));
    let modifier_sum = modifier::sum(world, entity_id, meter_id);
    let build_value = |unmodified: Meter, modifier_sum: Result<i64, Reason>| {
        let value = modifier_sum.and_then(|sum| meter::compute_value(def, &unmodified, sum));
        value.ok().map(ChangeValue::Number)
    };
    let previous_sum = previous_sum.unwrap_or(modifier_sum);
    let before = previous_meter.and_then(|meter| build_value(meter, previous_sum));
    Change::new(key, before, build_value(current, modifier_sum))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::entity::component::Modifier;
    use crate::game::pack_defs;
    use crate::game::pack_defs::entity::{self, ActorId};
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
        let changes = take(&defs, &mut world);
        assert_eq!(changes, [], "the key that came back is dropped");
        assert_eq!(world.read_key_count(), 1, "and still counted");
        modifier::apply(&defs, &mut world, &mira, "fatigue", -2, 99).unwrap();
        assert_eq!(read_rest(&world), Ok(1));
        let removed = (world.get_mut::<Modifier>(&entity_id)).set("fatigue", None);
        removed.unwrap();
        let changes = take(&defs, &mut world);
        assert_eq!(changes, [], "the meter and the modifier are dropped");
        assert_eq!(
            world.read_key_count(),
            2,
            "the meter's key was counted already; the modifier's key is new"
        );
    }
}
