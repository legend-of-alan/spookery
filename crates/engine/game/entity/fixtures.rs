//! The actor lifecycle only fixtures need: production has no path that adds or removes an actor.
//! Each component goes through its production writer where one exists.

use std::collections::BTreeMap;

use crate::ecs::{self, undo, Component as _};
use crate::game::component::{Act, ControlType, Flag, Item, Meter, Modifier, Visit, WieldedItem};
use crate::game::{component, entity, Save, WORLD_ACCESS};
use crate::Reason;

impl ecs::Writer<'_, Save> {
    /// Add `entity_id`, controlled as `control_type` says, standing at `place_id`: the two
    /// components every actor has, together.
    pub fn add_actor(
        &mut self,
        entity_id: &entity::Id,
        control_type: component::ControlType,
        place_id: &str,
    ) {
        self.put_value::<ControlType>(entity_id, Some(control_type));
        self.put_value::<component::Position>(entity_id, Some(place_id.into()));
    }

    /// Add `to_id`, standing at `place_id`, with everything `from_id` has.
    pub fn copy_actor(
        &mut self,
        from_id: &entity::Id,
        to_id: &entity::Id,
        place_id: &str,
    ) -> Result<(), Reason> {
        let reader = self.reader();
        let control_type = reader.get::<ControlType>(from_id).get();
        let act = reader
            .get::<Act>(from_id)
            .open_store(WORLD_ACCESS)
            .get(from_id)
            .cloned();
        let wielded_item_id = reader.get::<WieldedItem>(from_id).get().map(str::to_string);
        let items = collect_entries::<Item>(reader, from_id);
        let visits = collect_entries::<Visit>(reader, from_id);
        let meters = collect_entries::<Meter>(reader, from_id);
        let modifiers = collect_entries::<Modifier>(reader, from_id);
        let flags = collect_entries::<Flag>(reader, from_id);
        self.add_actor(to_id, control_type.ok_or(Reason::UnknownId)?, place_id);
        self.put_value::<Act>(to_id, act);
        for (id, count) in items {
            (self.get_mut::<Item>(to_id)).shift(&id, count.into(), None)?;
        }
        (self.get_mut::<WieldedItem>(to_id)).set(wielded_item_id.as_deref())?;
        for (place_id, path_ids) in visits {
            (self.get_mut::<Visit>(to_id)).set(&place_id, path_ids)?;
        }
        for (id, meter) in meters {
            self.get_mut::<Meter>(to_id).set(&id, Some(meter))?;
        }
        for (id, modifier) in modifiers {
            (self.get_mut::<Modifier>(to_id)).set(&id, Some(modifier))?;
        }
        for (id, ()) in flags {
            self.get_mut::<Flag>(to_id).set(&id, true)?;
        }
        Ok(())
    }

    /// Take `entity_id` off every store, its control type last.
    pub fn remove_actor(&mut self, entity_id: &entity::Id) -> Result<(), Reason> {
        let reader = self.reader();
        let visits = collect_entries::<Visit>(reader, entity_id);
        let items = collect_entries::<Item>(reader, entity_id);
        let meters = collect_entries::<Meter>(reader, entity_id);
        let modifiers = collect_entries::<Modifier>(reader, entity_id);
        let flags = collect_entries::<Flag>(reader, entity_id);
        (self.get_mut::<WieldedItem>(entity_id)).set(None)?;
        for (id, count) in items {
            (self.get_mut::<Item>(entity_id)).shift(&id, -i64::from(count), None)?;
        }
        for (id, _) in modifiers {
            self.get_mut::<Modifier>(entity_id).set(&id, None)?;
        }
        for (id, _) in meters {
            self.get_mut::<Meter>(entity_id).set(&id, None)?;
        }
        for (id, ()) in flags {
            self.get_mut::<Flag>(entity_id).set(&id, false)?;
        }
        for (place_id, _) in visits {
            let (save, transaction) = self.open_mut(WORLD_ACCESS);
            let entry = (entity_id.clone(), place_id);
            Visit::store_mut(save, WORLD_ACCESS).set(transaction, entry, None, [])?;
        }
        self.put_value::<Act>(entity_id, None);
        self.put_value::<component::Position>(entity_id, None);
        self.put_value::<ControlType>(entity_id, None);
        Ok(())
    }

    /// Give `entity_id` the one value of `C` it holds, or with `None` take it off, reporting nothing.
    fn put_value<C>(&mut self, entity_id: &entity::Id, value: Option<C::Value>)
    where
        C: ecs::Component<
            State = Save,
            Store = undo::Store<BTreeMap<entity::Id, <C as ecs::Component>::Value>>,
        >,
    {
        let (save, transaction) = self.open_mut(WORLD_ACCESS);
        let put = C::store_mut(save, WORLD_ACCESS).set(transaction, entity_id.clone(), value, []);
        put.expect("a write that reports nothing is never refused");
    }
}

/// `id`'s entries of `C`, as owned pairs.
fn collect_entries<C>(reader: ecs::Reader<'_, Save>, id: &entity::Id) -> Vec<(String, C::Value)>
where
    C: ecs::Component<State = Save, Store = undo::Store<ecs::Map<entity::Id, C>>>,
    C::Value: Clone,
{
    let component = reader.get::<C>(id);
    (component.iter())
        .map(|(id, value)| (id.to_string(), value.clone()))
        .collect()
}
