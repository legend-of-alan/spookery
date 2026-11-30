//! The actor lifecycle only fixtures need: production has no path that adds or removes an actor.
//! Each component goes through its production writer where one exists.

use std::collections::BTreeMap;

use crate::ecs::{self, nested_map};
use crate::game::component::{self, Meter};
use crate::game::{entity, WORLD_ACCESS};
use crate::pack_defs::entity::ActorId;
use crate::Reason;

impl ecs::Writer<'_, entity::Actors> {
    /// Add `actor`, controlled as `control_type` says, standing at `place`: the two stores every
    /// actor has, together.
    pub fn add_actor(
        &mut self,
        actor: &ActorId,
        control_type: component::ControlType,
        place: &str,
    ) {
        let (components, transaction) = self.open_mut(WORLD_ACCESS);
        let added = components
            .control_type
            .set(transaction, actor.clone(), Some(control_type), []);
        added.expect("a write that reports nothing is never refused");
        components.place.put(transaction, actor, Some(place.into()));
    }

    /// Add `to`, standing at `place`, with everything `from` has.
    pub fn copy_actor(&mut self, from: &ActorId, to: &ActorId, place: &str) -> Result<(), Reason> {
        let actors = self.reader().open(WORLD_ACCESS);
        let control_type = *actors.control_type.get(from).ok_or(Reason::UnknownId)?;
        let act = actors.acts.get(from).cloned();
        let wielded = actors.wielded.get(from).cloned();
        let items = collect_entries(&actors.items, from);
        let visited = collect_entries(&actors.visited, from);
        let meters = collect_entries(&actors.meters, from);
        let modifiers = collect_entries(&actors.modifiers, from);
        let flags = collect_entries(&actors.flags, from);
        self.add_actor(to, control_type, place);
        let (components, transaction) = self.open_mut(WORLD_ACCESS);
        components.acts.set(transaction, to.clone(), act, [])?;
        for (id, count) in items {
            (self.get_mut::<component::Item>(to)).shift(&id, count.into(), None)?;
        }
        (self.get_mut::<component::WieldedItem>(to)).set(wielded.as_deref())?;
        for (place_id, path_ids) in visited {
            (self.get_mut::<component::Visit>(to)).set(&place_id, path_ids)?;
        }
        for (key, meter) in meters {
            self.get_mut::<Meter>(to).set(&key, Some(meter))?;
        }
        for (id, modifier) in modifiers {
            (self.get_mut::<component::Modifier>(to)).set(&id, Some(modifier))?;
        }
        for (key, ()) in flags {
            self.get_mut::<component::Flag>(to).set(&key, true)?;
        }
        Ok(())
    }

    /// Take `actor` off every store, `control_type` last.
    pub fn remove_actor(&mut self, actor: &ActorId) -> Result<(), Reason> {
        let actors = self.reader().open(WORLD_ACCESS);
        let visited = collect_entries(&actors.visited, actor);
        let items = collect_entries(&actors.items, actor);
        let meters = collect_entries(&actors.meters, actor);
        let modifiers = collect_entries(&actors.modifiers, actor);
        let flags = collect_entries(&actors.flags, actor);
        (self.get_mut::<component::WieldedItem>(actor)).set(None)?;
        for (id, count) in items {
            (self.get_mut::<component::Item>(actor)).shift(&id, -i64::from(count), None)?;
        }
        for (id, _) in modifiers {
            self.get_mut::<component::Modifier>(actor).set(&id, None)?;
        }
        for (key, _) in meters {
            self.get_mut::<Meter>(actor).set(&key, None)?;
        }
        for (key, ()) in flags {
            self.get_mut::<component::Flag>(actor).set(&key, false)?;
        }
        let (components, transaction) = self.open_mut(WORLD_ACCESS);
        for (place, _) in visited {
            let entry = (actor.clone(), place);
            components.visited.set(transaction, entry, None, [])?;
        }
        components.acts.set(transaction, actor.clone(), None, [])?;
        components.place.put(transaction, actor, None);
        Ok((components.control_type).set(transaction, actor.clone(), None, [])?)
    }
}

/// `actor`'s entries in `map`, as owned pairs.
fn collect_entries<V: Clone>(
    map: &BTreeMap<(ActorId, String), V>,
    actor: &ActorId,
) -> Vec<(String, V)> {
    let entries = nested_map::list_entries(map, actor);
    entries
        .map(|(id, value)| (id.to_owned(), value.clone()))
        .collect()
}
