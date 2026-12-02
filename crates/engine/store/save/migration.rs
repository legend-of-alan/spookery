//! Migrate a save to the pack: what the pack no longer gives, what it adds, and the record that
//! takes the save there.

use crate::ecs;
use crate::entity;
use crate::game::component::{Meter, Modifier};
use crate::game::Save;
use crate::pack_defs::PackDefs;
use crate::rules::modifier;
use crate::store::records::{AddedMeter, DroppedMeter, MigrateRecord};
use crate::Reason;

use super::list_saved_meters;

/// Meters an entity lists that the pack no longer gives it.
pub(super) fn find_stale_meters(defs: &PackDefs, world: &ecs::World<Save>) -> Vec<DroppedMeter> {
    list_saved_meters(world)
        .filter(|(entity_id, id, _)| defs.get_meter_def(entity_id, id).is_none())
        .map(|(entity_id, id, _)| DroppedMeter {
            id: id.to_string(),
            entity_id: entity_id.clone(),
        })
        .collect()
}

/// Each modifier that the pack no longer defines, or now defines on another meter: the entity,
/// the modifier id and the modifier as the save holds it.
pub(super) fn find_stale_modifiers<'w>(
    defs: &PackDefs,
    world: &'w ecs::World<Save>,
) -> Vec<(&'w entity::Id, &'w str, &'w Modifier)> {
    let modifiers = world.reader().query::<&Modifier>();
    (modifiers.iter())
        .flat_map(|(_, modifiers)| modifiers.iter_with_id())
        .filter(|(_, id, modifier)| !modifier::is_defined(&defs.modifiers, id, modifier))
        .collect()
}

/// Each meter an entity carries and the save has no row for, at its def's `base`. An
/// entity the pack no longer defines is left out.
pub(super) fn find_added_meters(defs: &PackDefs, world: &ecs::World<Save>) -> Vec<AddedMeter> {
    let mut added_meters = Vec::new();
    for entity_id in defs
        .list_entity_def_ids()
        .intersection(world.reader().entity_ids())
    {
        let meters = world.reader().get::<Meter>(entity_id);
        let carried = defs.list_carried_meters(entity_id);
        added_meters.extend(carried.filter(|(id, _)| !meters.contains(id)).map(
            |(meter_id, def)| AddedMeter {
                id: meter_id.clone(),
                entity_id: entity_id.clone(),
                base: def.base,
            },
        ));
    }
    added_meters
}

/// What a migrate of `world` to the pack changes: each stale modifier and meter off, each entity
/// the pack no longer defines despawned, and each added meter at its def's `base`. It spawns
/// nothing.
pub(crate) fn build_record(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    pack_rev_after: String,
) -> Result<MigrateRecord, Reason> {
    let stale_modifiers = find_stale_modifiers(defs, world).into_iter();
    let mut dropped_modifier_ids: Vec<String> =
        stale_modifiers.map(|(_, id, _)| id.to_string()).collect();
    dropped_modifier_ids.sort();
    dropped_modifier_ids.dedup();
    let entity_ids = world.reader().entity_ids();
    Ok(MigrateRecord {
        pack_rev_before: world.pack_rev.clone(),
        pack_rev_after,
        state_rev_before: world.state_rev,
        state_rev_after: world.state_rev.checked_add(1).ok_or(Reason::OutOfRange)?,
        state_hash: String::new(),
        dropped_modifier_ids,
        dropped_meters: find_stale_meters(defs, world),
        added_meters: find_added_meters(defs, world),
        despawned_entity_ids: (entity_ids.difference(&defs.list_entity_def_ids()))
            .cloned()
            .collect(),
        restarts_replay: false,
        prev: String::new(),
        chain: String::new(),
    })
}

/// Migrate a save as `record` says, through the writers a round uses: take the dropped modifiers
/// off every entity and each dropped meter off its entity, despawn each despawned entity, give
/// each added meter to its entity, then stamp the record's `pack_rev_after` and `state_rev_after`.
/// Any other meter keeps its value. Live migrate and replay both call this. It does not touch the
/// disk, and it reads no hash or chain from the record.
pub(crate) fn run(world: &mut ecs::Writer<'_, Save>, record: &MigrateRecord) -> Result<(), Reason> {
    let modifiers = world.reader().query::<&Modifier>();
    let dropped: Vec<(entity::Id, String)> = (modifiers.iter())
        .flat_map(|(_, modifiers)| modifiers.iter_with_id())
        .filter(|(_, id, _)| {
            record
                .dropped_modifier_ids
                .iter()
                .any(|dropped_id| dropped_id == id)
        })
        .map(|(entity_id, id, _)| (entity_id.clone(), id.to_string()))
        .collect();
    for (entity_id, id) in &dropped {
        (world.get_mut::<Modifier>(entity_id)).set(id, None)?;
    }
    for meter in &record.dropped_meters {
        (world.get_mut::<Meter>(&meter.entity_id)).set(&meter.id, None)?;
    }
    for entity_id in &record.despawned_entity_ids {
        world.despawn(entity_id)?;
    }
    for AddedMeter {
        id,
        entity_id,
        base,
    } in &record.added_meters
    {
        let meter = Meter {
            base: *base,
            offset: 0,
        };
        (world.get_mut::<Meter>(entity_id)).set(id, Some(meter))?;
    }
    world.set_pack_rev(record.pack_rev_after.clone());
    world.set_state_rev(record.state_rev_after);
    world.accept();
    Ok(())
}
