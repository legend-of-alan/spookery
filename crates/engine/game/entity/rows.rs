//! A component's store as the save writes it: one row per entity, keyed by the id's text, such as
//! `rowan` or `place:docks_shop`. An entity that holds many of the component has them by entry id
//! in its row.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::game::pack_defs::entity;

pub(in crate::game) fn serialize<S: Serializer, V: Serialize>(
    map: &BTreeMap<(entity::Id, String), V>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut rows: BTreeMap<&entity::Id, BTreeMap<&str, &V>> = BTreeMap::new();
    for ((entity_id, entry_id), value) in map {
        rows.entry(entity_id).or_default().insert(entry_id, value);
    }
    values::serialize(&rows, serializer)
}

pub(in crate::game) fn deserialize<'de, D, V, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    V: Deserialize<'de>,
    T: From<BTreeMap<(entity::Id, String), V>>,
{
    let rows: BTreeMap<entity::Id, BTreeMap<String, V>> = values::deserialize(deserializer)?;
    let pairs = rows.into_iter().flat_map(|(entity_id, entries)| {
        let build_pair = move |(entry_id, value)| ((entity_id.clone(), entry_id), value);
        entries.into_iter().map(build_pair)
    });
    Ok(pairs.collect::<BTreeMap<_, _>>().into())
}

/// The ids set on each entity, such as its flags, with its row a list of them:
/// `mira: [calm, wary]`.
pub(in crate::game) mod lists {
    use super::*;

    pub(in crate::game) fn serialize<S: Serializer>(
        map: &BTreeMap<(entity::Id, String), ()>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut rows: BTreeMap<&entity::Id, Vec<&str>> = BTreeMap::new();
        for (entity_id, entry_id) in map.keys() {
            rows.entry(entity_id).or_default().push(entry_id);
        }
        values::serialize(&rows, serializer)
    }

    pub(in crate::game) fn deserialize<'de, D, T>(deserializer: D) -> Result<T, D::Error>
    where
        D: Deserializer<'de>,
        T: From<BTreeMap<(entity::Id, String), ()>>,
    {
        let rows: BTreeMap<entity::Id, Vec<String>> = values::deserialize(deserializer)?;
        let pairs = rows.into_iter().flat_map(|(entity_id, ids)| {
            let build_pair = move |entry_id| ((entity_id.clone(), entry_id), ());
            ids.into_iter().map(build_pair)
        });
        Ok(pairs.collect::<BTreeMap<_, _>>().into())
    }
}

/// The id of the entity whose row key is `text`.
fn parse_id<E: serde::de::Error>(text: &str) -> Result<entity::Id, E> {
    entity::Id::parse(text)
        .ok_or_else(|| E::custom(format!("'{text}' {}", entity::NOT_AN_ID_MESSAGE)))
}

/// A set of entities, as a list of their row keys in id order.
pub(in crate::game) mod ids {
    use super::*;

    pub(in crate::game) fn serialize<S: Serializer>(
        ids: &BTreeSet<entity::Id>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(ids.iter().map(entity::Id::to_string))
    }

    pub(in crate::game) fn deserialize<'de, D, T>(deserializer: D) -> Result<T, D::Error>
    where
        D: Deserializer<'de>,
        T: From<BTreeSet<entity::Id>>,
    {
        let texts = Vec::<String>::deserialize(deserializer)?;
        let ids = texts.iter().map(|text| parse_id(text));
        Ok(ids.collect::<Result<BTreeSet<_>, _>>()?.into())
    }
}

/// The one value each entity holds, as its row.
pub(in crate::game) mod values {
    use std::borrow::Borrow;

    use super::*;

    pub(in crate::game) fn serialize<S: Serializer, Id: Borrow<entity::Id>, V: Serialize>(
        map: &BTreeMap<Id, V>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_map(
            map.iter()
                .map(|(id, value)| (id.borrow().to_string(), value)),
        )
    }

    pub(in crate::game) fn deserialize<'de, D, V, T>(deserializer: D) -> Result<T, D::Error>
    where
        D: Deserializer<'de>,
        V: Deserialize<'de>,
        T: From<BTreeMap<entity::Id, V>>,
    {
        let rows = BTreeMap::<String, V>::deserialize(deserializer)?.into_iter();
        let rows = rows.map(|(text, value)| Ok((parse_id(&text)?, value)));
        Ok(rows.collect::<Result<BTreeMap<_, _>, _>>()?.into())
    }
}
