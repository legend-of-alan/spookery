//! The rows of a journal line: read from the save, diffed between two saves, and put back in.

use std::collections::{BTreeMap, BTreeSet};

use crate::game::{RowKey, Save};
use crate::Reason;

/// Save rows as a journal line records them. A key is a store and an entity's row key, as
/// `meters.briar`, or a key the save writes whole, as `round_index` or `entity_ids`. A value is
/// what the save holds there, `null` when it was taken off.
pub(crate) type Rows = BTreeMap<String, serde_json::Value>;

/// `save`'s value of each of `changed_row_keys`, and of each key it writes whole that is not a
/// store, such as `round_index`, where it differs from `header`. The second value is the save's
/// own header, for the next line to compare with.
pub(crate) fn build(
    save: &Save,
    changed_row_keys: &BTreeSet<RowKey>,
    header: &Rows,
) -> Result<(Rows, Rows), Reason> {
    let save = to_json_map(save)?;
    let mut rows = Rows::new();
    for (store_id, entity_id) in changed_row_keys {
        match save.get(*store_id) {
            Some(serde_json::Value::Object(store)) => {
                let row_key = entity_id.to_string();
                let value = store.get(&row_key).cloned();
                rows.insert(format!("{store_id}.{row_key}"), value.unwrap_or_default());
            }
            value => {
                rows.insert(store_id.to_string(), value.cloned().unwrap_or_default());
            }
        }
    }
    let header_now: Rows = (save.into_iter())
        .filter(|(_, value)| !value.is_object() && !value.is_array())
        .collect();
    rows.extend(diff_entries(header, &header_now));
    Ok((rows, header_now))
}

/// The rows that take `from` to `to`: each store row and each other key whose value differs.
pub(crate) fn diff(from: &Save, to: &Save) -> Result<Rows, Reason> {
    let (from, to) = (to_json_map(from)?, to_json_map(to)?);
    let mut rows = diff_entries(
        &from
            .iter()
            .filter(|(_, value)| !value.is_object())
            .collect(),
        &to.iter().filter(|(_, value)| !value.is_object()).collect(),
    );
    let (from_stores, to_stores) = (list_stores(&from), list_stores(&to));
    let empty = serde_json::Map::new();
    for store_id in from_stores.keys().chain(to_stores.keys()) {
        let from_rows = from_stores.get(store_id).copied().unwrap_or(&empty);
        let to_rows = to_stores.get(store_id).copied().unwrap_or(&empty);
        let changed = diff_entries(&from_rows.iter().collect(), &to_rows.iter().collect());
        rows.extend((changed.into_iter()).map(|(key, value)| (format!("{store_id}.{key}"), value)));
    }
    Ok(rows)
}

/// `save` with `rows` put in: a store row set in its store, or taken off with `null`, and any
/// other key set or taken off whole. A key the save does not have is `SCHEMA`.
pub(crate) fn apply(save: Save, rows: &Rows) -> Result<Save, Reason> {
    let mut save = to_json_map(&save)?;
    for (key, value) in rows {
        let (map, row_key) = match key.split_once('.') {
            Some((store_id, row_key)) => match save.get_mut(store_id) {
                Some(serde_json::Value::Object(store)) => (store, row_key),
                _ => return Err(Reason::Schema),
            },
            None => (&mut save, key.as_str()),
        };
        if value.is_null() {
            map.remove(row_key);
        } else {
            map.insert(row_key.to_string(), value.clone());
        }
    }
    serde_json::from_value(serde_json::Value::Object(save)).map_err(|_| Reason::Schema)
}

/// `save` as a JSON map of its top-level keys.
fn to_json_map(save: &Save) -> Result<JsonMap, Reason> {
    match serde_json::to_value(save) {
        Ok(serde_json::Value::Object(map)) => Ok(map),
        _ => Err(Reason::Schema),
    }
}

type JsonMap = serde_json::Map<String, serde_json::Value>;

/// Each store of `save`, by its id.
fn list_stores(save: &JsonMap) -> BTreeMap<&String, &JsonMap> {
    let stores = save
        .iter()
        .filter_map(|(key, value)| Some((key, value.as_object()?)));
    stores.collect()
}

/// Each key of `from` or `to` whose value differs, with its value in `to`, `null` when `to` has
/// none.
fn diff_entries<K: ToString + Ord, V: std::borrow::Borrow<serde_json::Value>>(
    from: &BTreeMap<K, V>,
    to: &BTreeMap<K, V>,
) -> Rows {
    let keys = from.keys().chain(to.keys()).collect::<BTreeSet<_>>();
    let get = |map: &BTreeMap<K, V>, key: &K| map.get(key).map(|value| value.borrow().clone());
    keys.into_iter()
        .filter(|key| get(from, key) != get(to, key))
        .map(|key| (key.to_string(), get(to, key).unwrap_or_default()))
        .collect()
}
