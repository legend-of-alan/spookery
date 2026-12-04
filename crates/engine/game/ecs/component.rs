//! What an entity holds. A marker type names each component; `Reader::get` borrows one entity's
//! share of its store, and `Writer::get_mut` writes it.

use std::collections::BTreeMap;

use crate::game::ecs::{self, nested_map, undo};

/// One component. The type that implements it is the component in code, and `Value` is what an
/// entity holds, or holds under each entry id.
pub trait Component: Sized {
    /// The live state that keeps the component's store.
    type State: ecs::Rollback;
    type Value: PartialEq + 'static;
    /// The one store of the component, for every kind of entity.
    type Store: EntityStore<EntityId<Self>> + 'static;
    /// The component's id, as change keys and a player's change view spell it.
    const ID: &'static str;
    /// The kinds of entity the component may be on.
    const KINDS: &'static [<Self::State as ecs::Rollback>::EntityKind];
    /// The store's id, as the save spells it.
    const STORE_ID: &'static str;
    /// The store, which only code that has the key reaches.
    fn store(
        state: &Self::State,
        access: <Self::State as ecs::Rollback>::WorldAccess,
    ) -> &Self::Store;
    /// The store to write, which only code that has the key reaches.
    fn store_mut(
        state: &mut Self::State,
        access: <Self::State as ecs::Rollback>::WorldAccess,
    ) -> &mut Self::Store;
}

/// The id of an entity component `C` may be on.
pub(crate) type EntityId<C> = <<C as Component>::State as ecs::Rollback>::EntityId;

/// The map a store keeps component `C` in when an entity holds many of it, one under each entry
/// id.
pub(crate) type Map<Id, C> = BTreeMap<(Id, String), <C as Component>::Value>;

/// Which entities a store has a component of.
pub trait EntityStore<Id> {
    /// The ids of the entities in the store, each once, in id order.
    fn list_entity_ids<'w>(&'w self) -> Box<dyn Iterator<Item = &'w Id> + 'w>;
    fn contains_entity(&self, id: &Id) -> bool;
}

/// Taking one entity's rows off a store.
pub(crate) trait EntityRemoval<Id> {
    /// Take each of the entity's rows off, reporting nothing.
    fn remove_entity<T: ecs::Rollback>(
        &mut self,
        transaction: &mut ecs::Transaction<T>,
        id: &Id,
    ) -> Result<(), ecs::Error>;
}

impl<Id: Ord + Clone, V: PartialEq> EntityStore<Id> for undo::Store<BTreeMap<(Id, String), V>> {
    fn list_entity_ids<'w>(&'w self) -> Box<dyn Iterator<Item = &'w Id> + 'w> {
        let mut last = None;
        let ids = self.keys().map(|(id, _)| id);
        Box::new(ids.filter(move |id| last.replace(*id) != Some(*id)))
    }

    fn contains_entity(&self, id: &Id) -> bool {
        nested_map::list_entries(self, id).next().is_some()
    }
}

impl<Id: Ord + Clone, V: PartialEq> EntityRemoval<Id> for undo::Store<BTreeMap<(Id, String), V>> {
    fn remove_entity<T: ecs::Rollback>(
        &mut self,
        transaction: &mut ecs::Transaction<T>,
        id: &Id,
    ) -> Result<(), ecs::Error> {
        let entries = nested_map::list_entries(self, id);
        let entry_ids: Vec<String> = entries.map(|(entry_id, _)| entry_id.to_string()).collect();
        (entry_ids.into_iter())
            .try_for_each(|entry_id| self.set(transaction, (id.clone(), entry_id), None, []))
    }
}

impl<Id: Ord + Clone, V: PartialEq> EntityStore<Id> for undo::Store<BTreeMap<Id, V>> {
    fn list_entity_ids<'w>(&'w self) -> Box<dyn Iterator<Item = &'w Id> + 'w> {
        Box::new(self.keys())
    }

    fn contains_entity(&self, id: &Id) -> bool {
        self.contains_key(id)
    }
}

impl<Id: Ord + Clone, V: PartialEq> EntityRemoval<Id> for undo::Store<BTreeMap<Id, V>> {
    fn remove_entity<T: ecs::Rollback>(
        &mut self,
        transaction: &mut ecs::Transaction<T>,
        id: &Id,
    ) -> Result<(), ecs::Error> {
        self.set(transaction, id.clone(), None, [])
    }
}

/// One entity's component `C`, borrowed from its store. Nothing is copied.
pub struct Ref<'w, 'id, C: Component> {
    pub(crate) reader: ecs::Reader<'w, C::State>,
    pub(crate) id: &'id EntityId<C>,
}

impl<'w, 'id, C: Component> Ref<'w, 'id, C> {
    pub(super) fn new(reader: ecs::Reader<'w, C::State>, id: &'id EntityId<C>) -> Self {
        Ref { reader, id }
    }
}

/// A component an entity holds many of, one under each id.
impl<'w, 'id, C> Ref<'w, 'id, C>
where
    C: Component<Store = undo::Store<Map<EntityId<C>, C>>>,
{
    /// What the entity holds under `entry_id`.
    pub fn get(&self, entry_id: &str) -> Option<&'w C::Value> {
        nested_map::get(
            C::store(self.reader.state, self.reader.access),
            self.id,
            entry_id,
        )
    }

    pub fn contains(&self, entry_id: &str) -> bool {
        self.get(entry_id).is_some()
    }

    /// Each id the entity holds with its value, in id order.
    pub fn iter(&self) -> impl Iterator<Item = (&'w str, &'w C::Value)> + use<'w, 'id, C> {
        nested_map::list_entries(C::store(self.reader.state, self.reader.access), self.id)
    }

    /// The same, each after the entity's id: a query's entities, walked one value at a time.
    pub fn iter_with_id(
        &self,
    ) -> impl Iterator<Item = (&'id EntityId<C>, &'w str, &'w C::Value)> + use<'w, 'id, C> {
        let id = self.id;
        self.iter()
            .map(move |(entry_id, value)| (id, entry_id, value))
    }
}

/// One entity's component `C`, to write. Every write is one `undo::Store::set`, with what it
/// reports.
pub struct Mut<'w, C: Component> {
    pub(crate) writer: ecs::Writer<'w, C::State>,
    pub(crate) id: &'w EntityId<C>,
}

impl<'w, C: Component> Mut<'w, C> {
    pub(super) fn new(writer: ecs::Writer<'w, C::State>, id: &'w EntityId<C>) -> Self {
        Mut { writer, id }
    }
}
