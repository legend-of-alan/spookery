//! The writes that migrate a save to the pack.

use crate::game::ecs;
use crate::game::entity::component::{Act, Meter, Modifier};
use crate::game::pack_defs::entity;
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::storage::save::reconciliation::pack_changes::{
    find_added_meters, find_stale_meters, find_stale_modifiers, AddedMeter,
};
use crate::Reason;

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
    let stale_ids: Vec<(entity::Id, String)> = stale_modifiers
        .map(|(entity_id, id, _)| (entity_id.clone(), id.to_string()))
        .collect();
    for (entity_id, id) in &stale_ids {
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
        world.despawn(entity_id);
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

/// Each actor whose pending action names a rule the pack no longer has.
fn find_stale_pending_actions<'w>(
    defs: &PackDefs,
    world: &'w ecs::World<Save>,
) -> Vec<&'w entity::Id> {
    let acts = world.reader().query::<&Act>();
    (acts.iter())
        .filter(|(_, act)| {
            let pending = act.get().pending.as_ref();
            pending.is_some_and(|pending| defs.rules.get(&pending.rule_id).is_none())
        })
        .map(|(entity_id, _)| entity_id)
        .collect()
}
