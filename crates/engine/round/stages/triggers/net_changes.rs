//! The net changes since the reports were last read: one per key, and one for each actor that stands somewhere
//! else.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::game::change::{self, Change};
use crate::game::ecs::{self, Component as _};
use crate::game::entity::component::{self, Area, Meter, Modifier, Transform};
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::rules::meter;
use spookery_protocol::ChangeValue;

/// The changes since the reports were last read, one per key from its first value to its last, less the
/// keys that came back to where they were, in key order. A meter reads as rules read it, as it was
/// when the reports were last read and as it is now, so a modifier's write also changes the meter it
/// adds to. An actor that moved also gives a `SpatialChange`. A move within one area gives only that.
pub(crate) fn run(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
) -> (Vec<Change>, Vec<SpatialChange>) {
    let mut net = BTreeMap::new();
    let mut meters_to_read: BTreeMap<_, Option<Option<Meter>>> = BTreeMap::new();
    let mut replaced_modifiers = BTreeMap::new();
    let mut replaced_areas = BTreeMap::new();
    let mut replaced_transforms = BTreeMap::new();
    for report in world.take_reports() {
        match report {
            change::Report::Change(change) => match net.entry(change.key.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(change);
                }
                Entry::Occupied(mut entry) => entry.get_mut().after = change.after,
            },
            change::Report::Meter(key, row) => {
                meters_to_read.entry(key).or_default().get_or_insert(row);
            }
            change::Report::Modifier(key, previous) => {
                replaced_modifiers.entry(key).or_insert(previous);
            }
            change::Report::Area(key, previous) => {
                replaced_areas.entry(key.entity_id).or_insert(previous);
            }
            change::Report::Transform(key, previous) => {
                replaced_transforms.entry(key.entity_id).or_insert(previous);
            }
            change::Report::Memory(_) => {}
        }
    }
    let build_value =
        |modifier: Option<&Modifier>| modifier.map(component::modifier::build_change_value);
    for (modifier_key, previous) in &replaced_modifiers {
        let entity_id = &modifier_key.entity_id;
        let entry_id = modifier_key.entry_id.as_deref().unwrap_or_default();
        let current = world.reader().get::<Modifier>(entity_id).get(entry_id);
        if let Some(modifier) = previous.as_ref().or(current) {
            let meter_key = change::Key::new(Meter::ID, entity_id, Some(&modifier.meter_id));
            meters_to_read.entry(meter_key).or_default();
        }
        let (before, after) = (build_value(previous.as_ref()), build_value(current));
        net.insert(
            modifier_key.clone(),
            Change::new(modifier_key.clone(), before, after),
        );
    }
    for (key, row) in meters_to_read {
        let change = build_meter_change(defs, world, key.clone(), row, &replaced_modifiers);
        net.insert(key, change);
    }
    for (entity_id, previous) in &replaced_areas {
        let key = change::Key::new(Area::ID, entity_id, None);
        let build_value =
            |area_id: Option<&AreaId>| Some(ChangeValue::Text(area_id?.as_str().to_string()));
        let after = build_value(world.reader().get::<Area>(entity_id).get());
        let change = Change::new(key.clone(), build_value(previous.as_ref()), after);
        net.insert(key, change);
    }
    let changed = net
        .into_values()
        .filter(|change| change.before != change.after);
    let changes = changed.collect();
    let spatial_changes = build_spatial_changes(world, &replaced_areas, &replaced_transforms);
    (changes, spatial_changes)
}

/// Where an actor stood when the reports were last read, and where it stands now: an area and a tile in it.
#[derive(Debug, PartialEq)]
pub(crate) struct SpatialChange {
    pub(super) actor_id: ActorId,
    pub(super) before: Option<(AreaId, Position)>,
    pub(super) after: Option<(AreaId, Position)>,
}

/// One change for each actor that stands somewhere else than when the reports were last read, in id order. An
/// area or a transform no write replaced reads as it is now.
fn build_spatial_changes(
    world: &ecs::World<Save>,
    replaced_areas: &BTreeMap<entity::Id, Option<AreaId>>,
    replaced_transforms: &BTreeMap<entity::Id, Option<Transform>>,
) -> Vec<SpatialChange> {
    let entity_ids: BTreeSet<_> = (replaced_areas.keys())
        .chain(replaced_transforms.keys())
        .collect();
    let changes = entity_ids.into_iter().filter_map(|entity_id| {
        let entity::Id::Actor(actor_id) = entity_id else {
            return None;
        };
        let area_now = world.reader().get::<Area>(entity_id).get();
        let transform_now = world.reader().get::<Transform>(entity_id).get();
        let area_before = (replaced_areas.get(entity_id)).map_or(area_now, Option::as_ref);
        let transform_before = replaced_transforms.get(entity_id).copied();
        let transform_before = transform_before.unwrap_or(transform_now);
        let build_area_position = |area_id: Option<&AreaId>, transform: Option<Transform>| {
            Some((area_id?.clone(), transform?.position))
        };
        Some(SpatialChange {
            actor_id: actor_id.clone(),
            before: build_area_position(area_before, transform_before),
            after: build_area_position(area_now, transform_now),
        })
    });
    changes
        .filter(|change| change.before != change.after)
        .collect()
}

/// Meter `key`'s change as rules read it. Before, from `previous_row` where a write handed it over
/// and from the meter as it is where none did, plus the actor's modifiers as they were when the
/// reports were last read: the ones on it now, with each in `replaced_modifiers` put back. After, as it is now.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::pack_defs;
    use crate::rules::modifier;
    use crate::testing;

    #[test]
    fn a_meter_that_comes_back_before_the_reports_are_read_is_not_reported() {
        let (mut defs, save) = testing::load_docks();
        let fatigue = pack_defs::modifier::Def {
            meter_id: "rest".to_string(),
            max_stacks: 1,
            hidden: false,
        };
        defs.modifiers.insert("fatigue".to_string(), fatigue);
        let mut world = ecs::World::new(save);
        let mut world = world.writer();
        world.open_round();
        let mira = ActorId::from("mira");
        let entity_id = entity::Id::Actor(mira.clone());
        for delta in [-1, 1] {
            let shifted = meter::shift(&defs, &mut world, &entity_id, "rest", delta);
            shifted.expect("rest moves");
        }
        let read_rest =
            |world: &ecs::World<Save>| meter::read_value(&defs, world, &entity_id, "rest");
        assert_eq!(read_rest(&world), Ok(3));
        let (changes, _) = run(&defs, &mut world);
        assert_eq!(changes, [], "the key that came back is dropped");
        modifier::apply(&defs, &mut world, &mira, "fatigue", -2, 99).unwrap();
        assert_eq!(read_rest(&world), Ok(1));
        let removed = (world.get_mut::<Modifier>(&entity_id)).set("fatigue", None);
        removed.unwrap();
        let (changes, _) = run(&defs, &mut world);
        assert_eq!(changes, [], "the meter and the modifier are dropped");
    }
}
