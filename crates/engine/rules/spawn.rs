//! Spawning: the one place that reads start values, and copies them into the save.

use std::collections::BTreeSet;

use crate::ecs;
use crate::entity;
use crate::game::component::{self, Meter, Note};
use crate::game::Save;
use crate::pack_defs::PackDefs;
use crate::rules::travel;
use crate::Reason;

/// Make each of `entity_ids` that the pack defines exist, with every start value of its def
/// copied into its components. From then on only the save's rows count.
pub(crate) fn spawn(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    entity_ids: &BTreeSet<entity::Id>,
) -> Result<(), Reason> {
    let all_start_values = defs.list_start_values();
    for start_values in all_start_values.filter(|values| entity_ids.contains(&values.entity_id)) {
        let entity_id = &start_values.entity_id;
        world.spawn(entity_id)?;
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
                let Some(def) = defs.cast.get(actor_id) else {
                    continue;
                };
                let control_type = def.control_type.into();
                (world.get_mut::<component::ControlType>(entity_id)).set(control_type)?;
                let place_id = def.place_id.as_str();
                (world.get_mut::<component::Position>(entity_id)).set(place_id)?;
                if control_type == component::ControlType::Pc {
                    let exits = travel::list_visible_exits(defs, world, actor_id);
                    let path_ids = exits.into_iter().map(|exit| exit.path_id).collect();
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
