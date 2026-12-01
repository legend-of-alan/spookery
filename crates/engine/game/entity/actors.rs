//! The actors' components, one store per component, keyed by actor id.

#[cfg(any(test, feature = "testing"))]
mod fixtures;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ecs::{self, nested_map, undo};
use crate::game::component::modifier::Modifier;
use crate::game::component::{self, Act, Meter};
use crate::game::{entity, Save, WORLD_ACCESS};
use crate::pack_defs::entity::ActorId;

/// Every actor's components, by actor id. An actor exists when it has a control type;
/// `control_type` and `place` have an entry for every actor, the rest only for actors holding
/// something the pack does not already give them.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Actors {
    /// Who controls each actor, a player or the engine. An actor exists when it has one.
    control_type: undo::Store<BTreeMap<ActorId, component::ControlType>>,
    /// Where each actor stands: in a place, or on a path while they walk.
    place: undo::DenseStore<ActorId, component::ActorLocation>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    wielded: undo::Store<BTreeMap<ActorId, String>>,
    /// Each place an actor has stood at the end of a round, with the path ids of the exits they
    /// saw there then.
    #[serde(with = "nested_map", skip_serializing_if = "BTreeMap::is_empty")]
    visited: undo::Store<ecs::Map<ActorId, component::Visit>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    acts: undo::Store<BTreeMap<ActorId, Act>>,
    #[serde(with = "nested_map")]
    items: undo::Store<ecs::Map<ActorId, component::Item>>,
    #[serde(with = "nested_map")]
    meters: undo::Store<ecs::Map<ActorId, Meter>>,
    /// The modifiers each actor holds, by modifier id.
    #[serde(with = "nested_map")]
    modifiers: undo::Store<ecs::Map<ActorId, Modifier>>,
    #[serde(with = "nested_map::lists")]
    flags: undo::Store<ecs::Map<ActorId, component::Flag>>,
}

impl ecs::Collection for Actors {
    type Id = ActorId;
    type Parent = Save;

    /// Only an actor the save lists.
    fn allows_write(&self, id: &ActorId) -> bool {
        self.control_type.contains_key(id)
    }

    fn list_ids(&self) -> ecs::Ids<'_, Self> {
        Box::new(self.control_type.keys())
    }
}

entity::has!(Actors, component::Item, items);
entity::has!(Actors, Meter, meters);
entity::has!(Actors, component::Flag, flags);
entity::has!(Actors, Modifier, modifiers);
entity::has!(Actors, component::Visit, visited);
entity::has!(Actors, component::ControlType, control_type: undo::Store<BTreeMap<ActorId, component::ControlType>>);
entity::has!(Actors, component::Place, place: undo::DenseStore<ActorId, component::ActorLocation>);
entity::has!(Actors, component::WieldedItem, wielded: undo::Store<BTreeMap<ActorId, String>>);
entity::has!(Actors, Act, acts: undo::Store<BTreeMap<ActorId, Act>>);

impl ecs::Reader<'_, Actors> {
    /// Whether the save lists actor `id`.
    pub fn contains(self, id: &ActorId) -> bool {
        self.open(WORLD_ACCESS).control_type.contains_key(id)
    }

    /// Each store's key, as the save writes it, with each actor id that store lists. The
    /// control type is left out: an actor exists when it has one.
    pub(crate) fn list_ids_by_store(&self) -> BTreeSet<(&'static str, &ActorId)> {
        let Actors {
            control_type: _,
            place,
            wielded,
            visited,
            acts,
            items,
            meters,
            modifiers,
            flags,
        } = self.open(WORLD_ACCESS);
        (place.keys().map(|id| ("place", id)))
            .chain(wielded.keys().map(|id| ("wielded", id)))
            .chain(visited.keys().map(|(id, _)| ("visited", id)))
            .chain(acts.keys().map(|id| ("acts", id)))
            .chain(items.keys().map(|(id, _)| ("items", id)))
            .chain(meters.keys().map(|(id, _)| ("meters", id)))
            .chain(modifiers.keys().map(|(id, _)| ("modifiers", id)))
            .chain(flags.keys().map(|(id, _)| ("flags", id)))
            .collect()
    }
}

impl Actors {
    /// Every store, as the history a rollback undoes and an accept clears.
    pub(in crate::game) fn history_mut(&mut self) -> [&mut dyn undo::History; 9] {
        let Actors {
            control_type,
            place,
            wielded,
            visited,
            acts,
            items,
            meters,
            modifiers,
            flags,
        } = self;
        [
            control_type,
            place,
            wielded,
            visited,
            acts,
            items,
            meters,
            modifiers,
            flags,
        ]
    }
}

/// `Option<&C>` gives what `&C` gives, or `None` for an entity without `C`. It names no entity ids,
/// so it never picks which entities a query walks: alone, it walks every actor. Only the actors
/// have it, as for the id.
impl<'a, C> ecs::QueryData<Actors> for Option<&'a C>
where
    &'a C: ecs::QueryData<Actors>,
{
    type Item<'w> = Option<<&'a C as ecs::QueryData<Actors>>::Item<'w>>;

    fn fetch<'w>(entities: ecs::Reader<'w, Actors>, id: &'w ActorId) -> Option<Self::Item<'w>> {
        Some(<&'a C>::fetch(entities, id))
    }
}

/// The actor's own id, in the place of Bevy's `Entity`. Only the actors have it, since no other
/// collection lists its entities.
impl ecs::QueryData<Actors> for ActorId {
    type Item<'w> = &'w ActorId;

    fn fetch<'w>(_: ecs::Reader<'w, Actors>, id: &'w ActorId) -> Option<&'w ActorId> {
        Some(id)
    }
}
