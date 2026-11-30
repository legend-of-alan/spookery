//! Reads that walk many entities of one collection, shaped like Bevy's `Query`: a query reads
//! `D` from each entity that passes the filter `F`. It only reads; writes go through a `Writer`.

use std::marker::PhantomData;

use crate::ecs;

/// Entity ids, in id order, as a query walks them.
pub(crate) type Ids<'w, E> = Box<dyn Iterator<Item = &'w <E as ecs::Collection>::Id> + 'w>;

/// What a query reads from each entity: a component, or a tuple of up to four of them. `&C` gives
/// the value of a component an entity holds one of, and a `Ref` of one it holds many of, by entry
/// id. A collection may give more, such as its ids.
pub trait QueryData<E: ecs::Collection> {
    // repeats module: mirrors Bevy's QueryData (Naming rule 8)
    type Item<'w>
    where
        E: 'w;

    /// The ids of the entities that have the first component this reads, or `None` when it reads
    /// none.
    fn list_candidate_ids<'w>(_: ecs::Reader<'w, E>) -> Option<Ids<'w, E>> {
        None
    }

    /// What entity `id` gives, or `None` when it lacks a component this reads.
    fn fetch<'w>(entities: ecs::Reader<'w, E>, id: &'w E::Id) -> Option<Self::Item<'w>>;
}

/// Which entities a query keeps: `With<C>`, `Without<C>`, or a tuple of up to four of them.
pub trait QueryFilter<E: ecs::Collection> {
    // repeats module: mirrors Bevy's QueryFilter (Naming rule 8)
    /// The ids of the entities that have the first component this requires, or `None` when it
    /// requires none.
    fn list_candidate_ids<'w>(_: ecs::Reader<'w, E>) -> Option<Ids<'w, E>> {
        None
    }

    /// Whether entity `id` passes.
    fn matches<'w>(entities: ecs::Reader<'w, E>, id: &'w E::Id) -> bool;
}

/// The entities of one collection that pass `F`, and what `D` reads from each. It walks the
/// ids of the first component `D` reads, else of the first `F` requires, else every entity
/// the collection lists; a component of an entity that does not exist is walked
/// too.
pub struct Query<'w, E, D, F = ()> {
    pub(super) entities: ecs::Reader<'w, E>,
    pub(super) data_and_filter: PhantomData<fn() -> (D, F)>,
}

impl<'w, E: ecs::Collection, D: QueryData<E>, F: QueryFilter<E>> Query<'w, E, D, F> {
    /// What each entity that passes gives, in id order. The items borrow the collection, not the
    /// query.
    pub fn iter(&self) -> impl Iterator<Item = D::Item<'w>> {
        let entities = self.entities;
        let entity_ids =
            D::list_candidate_ids(entities).or_else(|| F::list_candidate_ids(entities));
        let ids = entity_ids.unwrap_or_else(|| entities.components.list_ids());
        let passing = ids.filter(move |id| F::matches(entities, id));
        passing.filter_map(move |id| D::fetch(entities, id))
    }

    /// What entity `id` gives, if it passes. No caller uses it yet.
    pub fn get(&self, id: &'w E::Id) -> Option<D::Item<'w>> {
        let passes = F::matches(self.entities, id);
        passes.then(|| D::fetch(self.entities, id)).flatten()
    }

    /// Whether entity `id` passes and gives what `D` reads. No caller uses it yet.
    pub fn contains(&self, id: &'w E::Id) -> bool {
        self.get(id).is_some()
    }
}

/// Keep the entities that hold `C`.
pub struct With<C>(PhantomData<C>);

/// Keep the entities that do not hold `C`.
pub struct Without<C>(PhantomData<C>);

impl<E: ecs::Collection, C: 'static> QueryFilter<E> for With<C>
where
    for<'w> &'w C: QueryData<E>,
{
    fn list_candidate_ids<'w>(entities: ecs::Reader<'w, E>) -> Option<Ids<'w, E>> {
        <&C>::list_candidate_ids(entities)
    }

    fn matches<'w>(entities: ecs::Reader<'w, E>, id: &'w E::Id) -> bool {
        <&C>::fetch(entities, id).is_some()
    }
}

impl<E: ecs::Collection, C: 'static> QueryFilter<E> for Without<C>
where
    for<'w> &'w C: QueryData<E>,
{
    fn matches<'w>(entities: ecs::Reader<'w, E>, id: &'w E::Id) -> bool {
        <&C>::fetch(entities, id).is_none()
    }
}

impl<E: ecs::Collection> QueryFilter<E> for () {
    fn matches<'w>(_: ecs::Reader<'w, E>, _: &'w E::Id) -> bool {
        true
    }
}

/// A component an entity holds many of gives its `Ref`, to read by entry id.
impl<E, C> QueryData<E> for &C
where
    E: ecs::Has<C, Store = ecs::MapStore<E, C>>,
    C: ecs::Component,
{
    type Item<'w>
        = ecs::Ref<'w, E, C>
    where
        E: 'w;

    fn list_candidate_ids<'w>(entities: ecs::Reader<'w, E>) -> Option<Ids<'w, E>> {
        let mut last = None;
        let ids = (entities.components.store().keys()).map(|(id, _)| id);
        Some(Box::new(
            ids.filter(move |id| last.replace(*id) != Some(*id)),
        ))
    }

    fn fetch<'w>(entities: ecs::Reader<'w, E>, id: &'w E::Id) -> Option<Self::Item<'w>> {
        let value = entities.get::<C>(id);
        value.iter().next().is_some().then_some(value)
    }
}

/// Tuples of up to four parts read each part, and keep an entity when every part does.
macro_rules! tuples {
    ($($part:ident),+) => {
        impl<E: ecs::Collection, $($part: QueryData<E>),+> QueryData<E> for ($($part,)+) {
            type Item<'w> = ($($part::Item<'w>,)+) where E: 'w;

            fn list_candidate_ids<'w>(entities: ecs::Reader<'w, E>) -> Option<Ids<'w, E>> {
                None $(.or_else(|| $part::list_candidate_ids(entities)))+
            }

            fn fetch<'w>(entities: ecs::Reader<'w, E>, id: &'w E::Id) -> Option<Self::Item<'w>> {
                Some(($($part::fetch(entities, id)?,)+))
            }
        }

        impl<E: ecs::Collection, $($part: QueryFilter<E>),+> QueryFilter<E> for ($($part,)+) {
            fn list_candidate_ids<'w>(entities: ecs::Reader<'w, E>) -> Option<Ids<'w, E>> {
                None $(.or_else(|| $part::list_candidate_ids(entities)))+
            }

            fn matches<'w>(entities: ecs::Reader<'w, E>, id: &'w E::Id) -> bool {
                true $(&& $part::matches(entities, id))+
            }
        }
    };
}
tuples!(A, B);
tuples!(A, B, C);
tuples!(A, B, C, D);
