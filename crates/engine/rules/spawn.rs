//! Spawning: copies each entity's start values into the save.

use std::collections::BTreeSet;

use crate::game::ecs;
use crate::game::entity::component::{self, Meter, Note};
use crate::game::pack_defs::entity;
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::rules::travel;
use crate::Reason;

/// Make each of `entity_ids` exist, with every start value of its def copied into its components.
/// `UNKNOWN_ID` when the pack does not define one. From then on only the save's rows count.
/// Every place and path exists before any actor is placed, so a PC's first visit lists the paths
/// it sees. It ends with `accept`, so no rollback reaches past it.
pub(crate) fn run(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    entity_ids: &BTreeSet<entity::Id>,
) -> Result<(), Reason> {
    if !entity_ids.is_subset(&defs.list_entity_def_ids()) {
        return Err(Reason::UnknownId);
    }
    let all_start_values = defs.list_start_values();
    for start_values in all_start_values.filter(|values| entity_ids.contains(&values.entity_id)) {
        let entity_id = &start_values.entity_id;
        world.spawn_empty(entity_id)?;
        for flag_id in start_values.flag_ids {
            (world.get_mut::<component::Flag>(entity_id)).set(flag_id, true)?;
        }
        for (item_id, count) in start_values.item_counts.into_iter().flatten() {
            (world.get_mut::<component::Item>(entity_id)).shift(item_id, (*count).into(), None)?;
        }
        for (meter_id, def) in defs.list_carried_meters(entity_id) {
            let mut meter = Meter::from_def(def);
            if let Some(base) = start_values.meter_bases.get(meter_id) {
                meter.base = *base;
            }
            (world.get_mut::<Meter>(entity_id)).set(meter_id, Some(meter))?;
        }
    }
    for entity_id in entity_ids {
        match entity_id {
            entity::Id::Actor(actor_id) => {
                let def = defs.cast.get(actor_id).ok_or(Reason::UnknownId)?;
                let control_type = def.control_type.into();
                (world.get_mut::<component::ControlType>(entity_id)).set(control_type)?;
                let place_id = def.place_id.as_str();
                (world.get_mut::<component::Position>(entity_id)).set(place_id)?;
                if control_type == component::ControlType::Pc {
                    let path_ids = travel::list_visible_path_ids(defs, world, actor_id);
                    (world.get_mut::<component::Visit>(entity_id)).set(place_id, path_ids)?;
                }
            }
            entity::Id::World => {
                for (note_id, note) in &defs.world.notes {
                    let note = Note {
                        to_ids: note.to_ids.iter().cloned().collect(),
                        place_id: note.place_id.clone(),
                        text: note.text.clone(),
                    };
                    (world.get_mut::<Note>(entity_id)).leave(note_id, note)?;
                }
            }
            _ => {}
        }
    }
    world.accept();
    Ok(())
}
