//! The actors' components, one store per component, keyed by actor id.

#[cfg(any(test, feature = "testing"))]
mod fixtures;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ecs::component::modifier::Modifier;
use crate::ecs::component::{self, Act, Meter};
use crate::ecs::{entity, nested_map, undo, Reader};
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
    place: undo::DenseStore<component::ActorLocation>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    wielded: undo::Store<BTreeMap<ActorId, String>>,
    /// Each place an actor has stood at the end of a round, with the path ids of the exits they
    /// saw there then.
    #[serde(with = "nested_map", skip_serializing_if = "BTreeMap::is_empty")]
    visited: undo::Store<component::Map<ActorId, component::Visit>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    acts: undo::Store<BTreeMap<ActorId, Act>>,
    #[serde(with = "nested_map")]
    items: undo::Store<component::Map<ActorId, component::Item>>,
    #[serde(with = "nested_map")]
    meters: undo::Store<component::Map<ActorId, Meter>>,
    /// The modifiers each actor holds, by modifier id.
    #[serde(with = "nested_map")]
    modifiers: undo::Store<component::Map<ActorId, Modifier>>,
    #[serde(with = "nested_map::lists")]
    flags: undo::Store<component::Map<ActorId, component::Flag>>,
}

impl entity::Collection for Actors {
    type Id = ActorId;

    fn allows_write(&self, id: &ActorId) -> bool {
        self.control_type.contains_key(id)
    }

    fn list_ids(&self) -> entity::query::Ids<'_, Self> {
        Box::new(self.control_type.keys())
    }
}

entity::has!(Actors, component::Item, items);
entity::has!(Actors, Meter, meters);
entity::has!(Actors, component::Flag, flags);
entity::has!(Actors, Modifier, modifiers);
entity::has!(Actors, component::Visit, visited);
entity::has!(Actors, component::ControlType, control_type: undo::Store<BTreeMap<ActorId, component::ControlType>>);
entity::has!(Actors, component::Place, place: undo::DenseStore<component::ActorLocation>);
entity::has!(Actors, component::WieldedItem, wielded: undo::Store<BTreeMap<ActorId, String>>);
entity::has!(Actors, Act, acts: undo::Store<BTreeMap<ActorId, Act>>);

impl Reader<'_, Actors> {
    /// Whether the save lists actor `id`.
    pub fn contains(self, id: &ActorId) -> bool {
        entity::Collection::allows_write(self.components, id)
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
        } = self.components;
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
    pub(in crate::ecs) fn history_mut(&mut self) -> [&mut dyn undo::History; 9] {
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
