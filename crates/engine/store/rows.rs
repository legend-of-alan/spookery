//! The rows of a journal line: read from the save, diffed between two saves, and put back in.

use std::collections::{BTreeMap, BTreeSet};

use crate::game::{RowKey, Save};
use crate::Reason;

/// Save rows as a journal line records them whole. A key is a store and an entity's row key, as
/// `meters.briar`, or a key the save writes whole, as `round_index` or `entity_ids`. A value is
/// what the save holds there, `null` when it was taken off.
pub(crate) type Rows = BTreeMap<String, serde_json::Value>;

/// Row entries as a journal line records them, for a row that changed only in some of its
/// entries: by row key, as `notes.world`, each changed entry's value, `null` when it was taken
/// off. A row left with no entry is taken off.
pub(crate) type Entries = BTreeMap<String, BTreeMap<String, serde_json::Value>>;

/// The store whose rows are lists, which a line records whole.
const LIST_STORE: &str = "flags";

/// `save`'s value of each of `changed_row_keys`, and of each key it writes whole that is not a
/// store, such as `round_index`, where it differs from `header`. A row whose changed keys all
/// name an entry is recorded by those entries. The third value is the save's own header, for the
/// next line to compare with.
pub(crate) fn build(
    save: &Save,
    changed_row_keys: &BTreeSet<RowKey>,
    header: &Rows,
) -> Result<(Rows, Entries, Rows), Reason> {
    let save = to_json_map(save)?;
    let mut by_row: BTreeMap<(&str, String), Option<BTreeSet<&str>>> = BTreeMap::new();
    for (store_id, entity_id, entry_id) in changed_row_keys {
        let slot = by_row
            .entry((*store_id, entity_id.to_string()))
            .or_insert_with(|| Some(BTreeSet::new()));
        match (slot.as_mut(), entry_id) {
            (Some(entry_ids), Some(entry_id)) if *store_id != LIST_STORE => {
                entry_ids.insert(entry_id);
            }
            _ => *slot = None,
        }
    }
    let (mut rows, mut entries) = (Rows::new(), Entries::new());
    for ((store_id, row_key), entry_ids) in by_row {
        let Some(serde_json::Value::Object(store)) = save.get(store_id) else {
            rows.insert(
                store_id.to_string(),
                save.get(store_id).cloned().unwrap_or_default(),
            );
            continue;
        };
        let row = store.get(&row_key);
        let key = format!("{store_id}.{row_key}");
        match (entry_ids, row) {
            (Some(entry_ids), None | Some(serde_json::Value::Object(_))) => {
                let row = row.and_then(serde_json::Value::as_object);
                let values = entry_ids.into_iter().map(|entry_id| {
                    let value = row.and_then(|row| row.get(entry_id)).cloned();
                    (entry_id.to_string(), value.unwrap_or_default())
                });
                entries.insert(key, values.collect());
            }
            _ => {
                rows.insert(key, row.cloned().unwrap_or_default());
            }
        }
    }
    let header_now: Rows = (save.into_iter())
        .filter(|(_, value)| !value.is_object() && !value.is_array())
        .collect();
    rows.extend(diff_entries(header, &header_now));
    Ok((rows, entries, header_now))
}

/// The rows and entries that take `from` to `to`: each other key whose value differs, each entry
/// of a row of objects that differs, and each other row that differs whole.
pub(crate) fn diff(from: &Save, to: &Save) -> Result<(Rows, Entries), Reason> {
    let (from, to) = (to_json_map(from)?, to_json_map(to)?);
    let mut rows = diff_entries(
        &from
            .iter()
            .filter(|(_, value)| !value.is_object())
            .collect(),
        &to.iter().filter(|(_, value)| !value.is_object()).collect(),
    );
    let mut entries = Entries::new();
    let (from_stores, to_stores) = (list_stores(&from), list_stores(&to));
    let empty = serde_json::Map::new();
    for store_id in from_stores.keys().chain(to_stores.keys()) {
        let from_rows = from_stores.get(store_id).copied().unwrap_or(&empty);
        let to_rows = to_stores.get(store_id).copied().unwrap_or(&empty);
        let changed = diff_entries(&from_rows.iter().collect(), &to_rows.iter().collect());
        for (row_key, value) in changed {
            let key = format!("{store_id}.{row_key}");
            let (from_row, to_row) = (from_rows.get(&row_key), to_rows.get(&row_key));
            match (as_entries(from_row, &empty), as_entries(to_row, &empty)) {
                (Some(from_row), Some(to_row)) if store_id.as_str() != LIST_STORE => {
                    let from_row = from_row.iter().collect();
                    entries.insert(key, diff_entries(&from_row, &to_row.iter().collect()));
                }
                _ => {
                    rows.insert(key, value);
                }
            }
        }
    }
    Ok((rows, entries))
}

/// A row as its entries: `empty` for no row, `None` for a row that is not an object.
fn as_entries<'r>(row: Option<&'r serde_json::Value>, empty: &'r JsonMap) -> Option<&'r JsonMap> {
    match row {
        None => Some(empty),
        Some(row) => row.as_object(),
    }
}

/// `save` with `rows` and `entries` put in: a store row set in its store, or taken off with
/// `null`, an entry set in its row or taken off, and any other key set or taken off whole. A key
/// the save does not have is `SCHEMA`.
pub(crate) fn apply(save: Save, rows: &Rows, entries: &Entries) -> Result<Save, Reason> {
    let mut save = to_json_map(&save)?;
    apply_json(&mut save, rows, entries)?;
    from_json_map(save)
}

/// `apply` on the save's JSON map, for a replay that reads the save back only at a hash.
pub(crate) fn apply_json(save: &mut JsonMap, rows: &Rows, entries: &Entries) -> Result<(), Reason> {
    for (key, value) in rows {
        let (map, row_key) = match key.split_once('.') {
            Some((store_id, row_key)) => match save.get_mut(store_id) {
                Some(serde_json::Value::Object(store)) => (store, row_key),
                _ => return Err(Reason::Schema),
            },
            None => (&mut *save, key.as_str()),
        };
        if value.is_null() {
            map.remove(row_key);
        } else {
            map.insert(row_key.to_string(), value.clone());
        }
    }
    for (key, values) in entries {
        let Some((store_id, row_key)) = key.split_once('.') else {
            return Err(Reason::Schema);
        };
        let Some(serde_json::Value::Object(store)) = save.get_mut(store_id) else {
            return Err(Reason::Schema);
        };
        let row = store
            .entry(row_key.to_string())
            .or_insert_with(|| serde_json::Value::Object(JsonMap::new()));
        let serde_json::Value::Object(row_entries) = row else {
            return Err(Reason::Schema);
        };
        for (entry_id, value) in values {
            if value.is_null() {
                row_entries.remove(entry_id);
            } else {
                row_entries.insert(entry_id.clone(), value.clone());
            }
        }
        if row_entries.is_empty() {
            store.remove(row_key);
        }
    }
    Ok(())
}

/// `save` as a JSON map of its top-level keys.
pub(crate) fn to_json_map(save: &Save) -> Result<JsonMap, Reason> {
    match serde_json::to_value(save) {
        Ok(serde_json::Value::Object(map)) => Ok(map),
        _ => Err(Reason::Schema),
    }
}

/// The save a JSON map of its top-level keys holds.
pub(crate) fn from_json_map(save: JsonMap) -> Result<Save, Reason> {
    serde_json::from_value(serde_json::Value::Object(save)).map_err(|_| Reason::Schema)
}

pub(crate) type JsonMap = serde_json::Map<String, serde_json::Value>;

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
