//! Maps keyed by a parent's id and an entry's id.

use std::collections::BTreeMap;

/// The key `id` has under `parent`. It clones both: std's maps look a key up by a borrowed
/// form only through `Borrow`, which a pair of owned strings cannot give to `(&Id, &str)`.
fn build_key<Id: Clone>(parent: &Id, id: &str) -> (Id, String) {
    (parent.clone(), id.to_string())
}

/// The entry `id` that `parent` holds in a map keyed by `(parent, id)`.
pub(crate) fn get<'a, Id: Ord + Clone, V>(
    map: &'a BTreeMap<(Id, String), V>,
    parent: &Id,
    id: &str,
) -> Option<&'a V> {
    map.get(&build_key(parent, id))
}

/// The entries `parent` holds in a map keyed by `(parent, id)`, in id order.
pub(crate) fn list_entries<'w, 'id, Id: Ord + Clone, V>(
    map: &'w BTreeMap<(Id, String), V>,
    parent: &'id Id,
) -> impl Iterator<Item = (&'w str, &'w V)> + use<'w, 'id, Id, V> {
    map.range(build_key(parent, "")..)
        .take_while(move |((parent_id, _), _)| parent_id == parent)
        .map(|((_, id), value)| (id.as_str(), value))
}
