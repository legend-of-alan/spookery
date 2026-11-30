//! What an entity holds. A marker type names each component; `Reader::get` borrows one entity's
//! share of its store, and `Writer::get_mut` writes it.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::marker::PhantomData;

use crate::ecs::{nested_map, Collection, Has, MapStore, Reader, Writer};

/// One component. The type that implements it is the component in code, and `Value` is what an
/// entity holds under each entry id.
pub trait Component {
    type Value: PartialEq + Debug + 'static;
    /// The component's id, as change keys and a player's change view spell it.
    const ID: &'static str;
}

/// The map a store keeps component `C` in, for a collection whose ids are `Id`.
pub(crate) type Map<Id, C> = BTreeMap<(Id, String), <C as Component>::Value>;

/// One entity's component `C`, borrowed from its collection's store. Nothing is copied.
pub struct Ref<'w, E: Collection, C: Component> {
    pub(crate) entities: Reader<'w, E>,
    pub(crate) id: &'w E::Id,
    component: PhantomData<C>,
}

impl<'w, E: Collection, C: Component> Ref<'w, E, C> {
    pub(super) fn new(entities: Reader<'w, E>, id: &'w E::Id) -> Self {
        Ref {
            entities,
            id,
            component: PhantomData,
        }
    }
}

/// A component an entity holds many of, one under each id.
impl<'w, E, C> Ref<'w, E, C>
where
    E: Has<C, Store = MapStore<E, C>>,
    C: Component,
{
    /// What the entity holds under `entry_id`.
    pub fn get(&self, entry_id: &str) -> Option<&'w C::Value> {
        nested_map::get(self.entities.components.store(), self.id, entry_id)
    }

    pub fn contains(&self, entry_id: &str) -> bool {
        self.get(entry_id).is_some()
    }

    /// Each id the entity holds with its value, in id order.
    pub fn iter(&self) -> impl Iterator<Item = (&'w str, &'w C::Value)> {
        nested_map::list_entries(self.entities.components.store(), self.id)
    }

    /// The same, each after the entity's id: a query's entities, walked one value at a time.
    pub fn iter_with_id(&self) -> impl Iterator<Item = (&'w E::Id, &'w str, &'w C::Value)> {
        let id = self.id;
        self.iter()
            .map(move |(entry_id, value)| (id, entry_id, value))
    }
}

/// One entity's component `C`, to write. Every write is one `undo::Store::set`, with what it
/// reports.
pub struct Mut<'w, E: Collection, C: Component> {
    pub(crate) writer: Writer<'w, E>,
    pub(crate) id: &'w E::Id,
    component: PhantomData<C>,
}

impl<'w, E: Collection, C: Component> Mut<'w, E, C> {
    pub(super) fn new(writer: Writer<'w, E>, id: &'w E::Id) -> Self {
        Mut {
            writer,
            id,
            component: PhantomData,
        }
    }
}
