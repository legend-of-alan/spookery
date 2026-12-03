//! Migrate a save to the pack: what the pack no longer gives, what it adds, and the writes that
//! take the save there.

use crate::ecs;
use crate::entity;
use crate::game::component::{Act, Meter, Modifier};
use crate::game::Save;
use crate::pack_defs::PackDefs;
use crate::rules::modifier;
use crate::Reason;

use super::list_saved_meters;

/// One meter an entity lists that the pack no longer gives it.
pub(super) struct DroppedMeter {
    pub(super) id: String,
    pub(super) entity_id: entity::Id,
}

/// One meter the pack gives an entity that the save has no row for, and the base it starts at.
pub(super) struct AddedMeter {
    pub(super) id: String,
    pub(super) entity_id: entity::Id,
    pub(super) base: i64,
}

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

/// Each actor whose pending action names a rule the pack no longer has.
fn find_stale_pending_actions<'w>(
    defs: &PackDefs,
    world: &'w ecs::World<Save>,
) -> Vec<&'w entity::Id> {
    let acts = world.reader().query::<&Act>();
    (acts.iter())
        .filter(|(_, act)| {
            let pending = act.get().pending.as_ref();
            pending.is_some_and(|pending| defs.rules.get(&pending.rule).is_none())
        })
        .map(|(entity_id, _)| entity_id)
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

/// Migrate `world` to the pack through the writers a round uses: take each stale modifier off
/// every entity and each stale meter off its entity, despawn each entity the pack no longer
/// defines, give each added meter to its entity at its def's `base`, end each pending action whose
/// rule the pack no longer has, and stamp `pack_rev`. Any other row keeps its value. It spawns
/// nothing and does not touch the disk.
pub(crate) fn run(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    pack_rev: String,
) -> Result<(), Reason> {
    let stale_modifiers = find_stale_modifiers(defs, world).into_iter();
    let dropped: Vec<(entity::Id, String)> = stale_modifiers
        .map(|(entity_id, id, _)| (entity_id.clone(), id.to_string()))
        .collect();
    for (entity_id, id) in &dropped {
        (world.get_mut::<Modifier>(entity_id)).set(id, None)?;
    }
    for meter in find_stale_meters(defs, world) {
        (world.get_mut::<Meter>(&meter.entity_id)).set(&meter.id, None)?;
    }
    let entity_ids = world.reader().entity_ids();
    let despawned: Vec<entity::Id> = (entity_ids.difference(&defs.list_entity_def_ids()))
        .cloned()
        .collect();
    for entity_id in &despawned {
        world.despawn(entity_id)?;
    }
    for AddedMeter {
        id,
        entity_id,
        base,
    } in find_added_meters(defs, world)
    {
        let meter = Meter { base, offset: 0 };
        (world.get_mut::<Meter>(&entity_id)).set(&id, Some(meter))?;
    }
    let stale_actions: Vec<entity::Id> = (find_stale_pending_actions(defs, world).into_iter())
        .cloned()
        .collect();
    for entity_id in &stale_actions {
        world.get_mut::<Act>(entity_id).take_pending()?;
    }
    world.set_pack_rev(pack_rev);
    world.accept();
    Ok(())
}
