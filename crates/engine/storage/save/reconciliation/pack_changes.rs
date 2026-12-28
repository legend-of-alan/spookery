//! What the pack no longer gives or newly adds to a save, which `spook migrate` drops and adds.

use crate::game::ecs;
use crate::game::entity::component::{Meter, Modifier};
use crate::game::pack_defs::entity;
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::rules::modifier;

/// One meter an entity lists that the pack no longer gives it.
pub(crate) struct StaleMeter {
    pub(crate) id: String,
    pub(crate) entity_id: entity::Id,
}

/// One meter the pack gives an entity that the save has no row for, and the base it starts at.
pub(crate) struct AddedMeter {
    pub(crate) id: String,
    pub(crate) entity_id: entity::Id,
    pub(crate) base: i64,
}

/// Meters an entity lists that the pack no longer gives it.
pub(crate) fn find_stale_meters(defs: &PackDefs, world: &ecs::World<Save>) -> Vec<StaleMeter> {
    list_saved_meters(world)
        .filter(|(entity_id, id, _)| defs.get_meter_def(entity_id, id).is_none())
        .map(|(entity_id, id, _)| StaleMeter {
            id: id.to_string(),
            entity_id: entity_id.clone(),
        })
        .collect()
}

/// Each modifier that the pack no longer defines, or now defines on another meter: the entity,
/// the modifier id and the modifier as the save holds it.
pub(crate) fn find_stale_modifiers<'w>(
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
pub(crate) fn find_added_meters(defs: &PackDefs, world: &ecs::World<Save>) -> Vec<AddedMeter> {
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

/// Every meter the save lists, with the entity that holds it.
pub(super) fn list_saved_meters(
    world: &ecs::World<Save>,
) -> impl Iterator<Item = (&entity::Id, &str, &Meter)> {
    let meters = world.reader().query::<&Meter>();
    (meters.iter()).flat_map(|(_, meters)| meters.iter_with_id())
}
