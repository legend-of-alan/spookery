//! The rows and entries that differ between two saves, as a journal line stores them: read from
//! the save, compared between two saves, and put back in.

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

/// The rows and entries that differ between two saves: the rows a journal line stores whole, and
/// the entries of each row that differs only in some of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub rows: Rows,
    pub entries: Entries,
}

/// The diff of `save`'s value of each of `changed_row_keys`, and of each key it writes whole that
/// is not a store, such as `round_index`, where it differs from `header`. A row that is an object
/// and whose changed keys all name an entry is recorded by those entries. A list row, or a row
/// taken off, is recorded whole. The second value is the save's own header, for the next line to
/// compare with. With no changed row key, only the header is read from the save.
pub(crate) fn build(
    save: &Save,
    changed_row_keys: &BTreeSet<RowKey>,
    header: &Rows,
) -> Result<(Diff, Rows), Reason> {
    let next_header = build_header(save);
    let (mut rows, mut entries) = (compare_entries(header, &next_header), Entries::new());
    if changed_row_keys.is_empty() {
        return Ok((Diff { rows, entries }, next_header));
    }
    let save = to_json_map(save)?;
    let mut by_row: BTreeMap<(&str, String), Option<BTreeSet<&str>>> = BTreeMap::new();
    for (store_id, entity_id, entry_id) in changed_row_keys {
        let slot = by_row
            .entry((*store_id, entity_id.to_string()))
            .or_insert_with(|| Some(BTreeSet::new()));
        match (slot.as_mut(), entry_id) {
            (Some(entry_ids), Some(entry_id)) => {
                entry_ids.insert(entry_id);
            }
            _ => *slot = None,
        }
    }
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
            (Some(entry_ids), Some(serde_json::Value::Object(_))) => {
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
    Ok((Diff { rows, entries }, next_header))
}

/// `save`'s keys that are not stores, with the values `serde_json::to_value(save)` gives them.
fn build_header(save: &Save) -> Rows {
    let mut header = Rows::from([
        ("schema".to_string(), save.schema.clone().into()),
        ("world".to_string(), save.world_id.clone().into()),
        ("pack_rev".to_string(), save.pack_rev.clone().into()),
        ("rules_rev".to_string(), save.rules_rev.into()),
        ("state_rev".to_string(), save.state_rev.into()),
        ("round_index".to_string(), save.round_index.into()),
        ("world_time".to_string(), save.world_time.into()),
        (
            "last_round_at".to_string(),
            save.last_round_at.clone().into(),
        ),
    ]);
    if !save.seed.is_empty() {
        header.insert("seed".to_string(), save.seed.clone().into());
    }
    header
}

/// The diff that takes `from` to `to`: each other key whose value differs, each entry
/// of a row of objects that differs, and each other row that differs whole.
pub(crate) fn compare(from: &Save, to: &Save) -> Result<Diff, Reason> {
    let (from, to) = (to_json_map(from)?, to_json_map(to)?);
    let mut rows = compare_entries(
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
        let changed = compare_entries(&from_rows.iter().collect(), &to_rows.iter().collect());
        for (row_key, value) in changed {
            let key = format!("{store_id}.{row_key}");
            let (from_row, to_row) = (from_rows.get(&row_key), to_rows.get(&row_key));
            match (as_entries(from_row, &empty), as_entries(to_row, &empty)) {
                (Some(from_row), Some(to_row)) => {
                    let from_row = from_row.iter().collect();
                    entries.insert(key, compare_entries(&from_row, &to_row.iter().collect()));
                }
                _ => {
                    rows.insert(key, value);
                }
            }
        }
    }
    Ok(Diff { rows, entries })
}

/// A row as its entries: `empty` for no row, `None` for a row that is not an object.
fn as_entries<'r>(row: Option<&'r serde_json::Value>, empty: &'r JsonMap) -> Option<&'r JsonMap> {
    match row {
        None => Some(empty),
        Some(row) => row.as_object(),
    }
}

/// `save` with `diff` put in: a store row set in its store, or taken off with
/// `null`, an entry set in its row or taken off, and any other key set or taken off whole. A key
/// the save does not have is `SCHEMA`.
pub(crate) fn apply(save: Save, diff: &Diff) -> Result<Save, Reason> {
    let mut save = to_json_map(&save)?;
    for (key, value) in &diff.rows {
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
    for (key, values) in &diff.entries {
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
fn compare_entries<K: ToString + Ord, V: std::borrow::Borrow<serde_json::Value>>(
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{build, Rows};
    use crate::testing;

    #[test]
    fn a_built_header_matches_the_serialized_save_and_diffs_against_the_last_header() {
        let (_, mut save) = testing::load_docks();
        let mut last_header = Rows::new();
        for seed in ["", "chosen"] {
            save.seed = seed.to_string();
            let (_, header) = build(&save, &BTreeSet::new(), &Rows::new()).unwrap();
            let serialized = serde_json::to_value(&save).unwrap();
            let full_header: Rows = (serialized.as_object().unwrap().iter())
                .filter(|(_, value)| !value.is_object() && !value.is_array())
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            assert_eq!(header, full_header);
            last_header = header;
        }
        save.round_index += 1;
        let (diff, _) = build(&save, &BTreeSet::new(), &last_header).unwrap();
        let round_index_row = ("round_index".to_string(), save.round_index.into());
        assert_eq!(diff.rows, Rows::from([round_index_row]));
    }
}
