//! Reads that walk many entities, shaped like Bevy's `Query`: a query reads `D` from each entity
//! that passes the filter `F`. It only reads; writes go through a `Writer`.

use std::marker::PhantomData;

use crate::ecs::{self, EntityStore as _};

/// Entity ids, in id order, as a query walks them.
type Ids<'w, T> = Box<dyn Iterator<Item = &'w <T as ecs::Rollback>::EntityId> + 'w>;

/// What a query reads from each entity: a component, as its `Ref`, or a tuple of up to four of
/// them.
pub trait QueryData<T: ecs::Rollback> {
    // repeats module: mirrors Bevy's QueryData (Naming rule 8)
    type Item<'w>
    where
        T: 'w;

    /// The ids of the entities that have the first component this reads.
    fn list_entity_ids<'w>(reader: ecs::Reader<'w, T>) -> Ids<'w, T>;

    /// What entity `id` gives, or `None` when it lacks a component this reads.
    fn fetch<'w>(reader: ecs::Reader<'w, T>, id: &'w T::EntityId) -> Option<Self::Item<'w>>;
}

/// Which entities a query keeps: `With<C>`, `Without<C>`, or a tuple of up to four of them.
pub trait QueryFilter<T: ecs::Rollback> {
    // repeats module: mirrors Bevy's QueryFilter (Naming rule 8)
    /// Whether entity `id` passes.
    fn matches<'w>(reader: ecs::Reader<'w, T>, id: &'w T::EntityId) -> bool;
}

/// The entities that pass `F`, and what `D` reads from each. It walks the store of the first
/// component `D` reads; a component of an entity that does not exist is walked too.
pub struct Query<'w, T: ecs::Rollback, D, F = ()> {
    pub(super) reader: ecs::Reader<'w, T>,
    pub(super) data_and_filter: PhantomData<fn() -> (D, F)>,
}

impl<'w, T: ecs::Rollback, D: QueryData<T>, F: QueryFilter<T>> Query<'w, T, D, F> {
    /// Each entity that passes, in id order, with what it gives. The items borrow the world, not
    /// the query.
    pub fn iter(&self) -> impl Iterator<Item = (&'w T::EntityId, D::Item<'w>)> {
        let reader = self.reader;
        let passing = D::list_entity_ids(reader).filter(move |id| F::matches(reader, id));
        passing.filter_map(move |id| Some((id, D::fetch(reader, id)?)))
    }

    /// What entity `id` gives, if it passes.
    pub fn get(&self, id: &'w T::EntityId) -> Option<D::Item<'w>> {
        let passes = F::matches(self.reader, id);
        passes.then(|| D::fetch(self.reader, id)).flatten()
    }

    /// Whether entity `id` passes and gives what `D` reads.
    pub fn contains(&self, id: &'w T::EntityId) -> bool {
        self.get(id).is_some()
    }
}

/// Keep the entities that hold `C`.
pub struct With<C>(PhantomData<C>);

/// Keep the entities that do not hold `C`.
pub struct Without<C>(PhantomData<C>);

impl<T: ecs::Rollback, C: 'static> QueryFilter<T> for With<C>
where
    for<'w> &'w C: QueryData<T>,
{
    fn matches<'w>(reader: ecs::Reader<'w, T>, id: &'w T::EntityId) -> bool {
        <&C>::fetch(reader, id).is_some()
    }
}

impl<T: ecs::Rollback, C: 'static> QueryFilter<T> for Without<C>
where
    for<'w> &'w C: QueryData<T>,
{
    fn matches<'w>(reader: ecs::Reader<'w, T>, id: &'w T::EntityId) -> bool {
        <&C>::fetch(reader, id).is_none()
    }
}

impl<T: ecs::Rollback> QueryFilter<T> for () {
    fn matches<'w>(_: ecs::Reader<'w, T>, _: &'w T::EntityId) -> bool {
        true
    }
}

impl<C: ecs::Component> QueryData<C::State> for &C {
    type Item<'w>
        = ecs::Ref<'w, 'w, C>
    where
        C::State: 'w;

    fn list_entity_ids<'w>(reader: ecs::Reader<'w, C::State>) -> Ids<'w, C::State> {
        C::store(reader.state, reader.access).list_entity_ids()
    }

    fn fetch<'w>(
        reader: ecs::Reader<'w, C::State>,
        id: &'w ecs::EntityId<C>,
    ) -> Option<Self::Item<'w>> {
        let component = reader.get::<C>(id);
        component
            .open_store(reader.access)
            .contains_entity(id)
            .then_some(component)
    }
}

/// Tuples of up to four parts read each part, and keep an entity when every part does.
macro_rules! tuples {
    ($first:ident, $($part:ident),+) => {
        impl<T: ecs::Rollback, $first: QueryData<T>, $($part: QueryData<T>),+> QueryData<T>
            for ($first, $($part,)+)
        {
            type Item<'w> = ($first::Item<'w>, $($part::Item<'w>,)+) where T: 'w;

            fn list_entity_ids<'w>(reader: ecs::Reader<'w, T>) -> Ids<'w, T> {
                $first::list_entity_ids(reader)
            }

            fn fetch<'w>(reader: ecs::Reader<'w, T>, id: &'w T::EntityId) -> Option<Self::Item<'w>> {
                Some(($first::fetch(reader, id)?, $($part::fetch(reader, id)?,)+))
            }
        }

        impl<T: ecs::Rollback, $first: QueryFilter<T>, $($part: QueryFilter<T>),+> QueryFilter<T>
            for ($first, $($part,)+)
        {
            fn matches<'w>(reader: ecs::Reader<'w, T>, id: &'w T::EntityId) -> bool {
                $first::matches(reader, id) $(&& $part::matches(reader, id))+
            }
        }
    };
}
tuples!(A, B);
tuples!(A, B, C);
tuples!(A, B, C, D);
