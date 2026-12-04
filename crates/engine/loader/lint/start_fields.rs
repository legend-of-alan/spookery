//! Lints on start fields: the places, items, flags, meter bases and notes entities start with.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::entity;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::PlaceId;
use crate::game::pack_defs::grammar::Object;
use crate::game::pack_defs::rule::TargetKind;
use crate::game::pack_defs::start;
use crate::loader::lint::entity_defs::EntityDefs;
use crate::loader::lint::refuse_unknown_item;
use crate::loader::rule_list::compile;
use crate::loader::{map, world};
use crate::rules::meter;

/// The refusals of every start field in `entity_defs` and `world_def`, with `items` the pack's
/// items. `files_by_entity_id` holds each actor's, place's and story's file, and
/// `note_indexes_by_id` each note's index in `world/world.yaml`.
pub(in crate::loader) fn run(
    entity_defs: &EntityDefs,
    items: &BTreeMap<String, pack_defs::item::Def>,
    world_def: &pack_defs::world::Def,
    files_by_entity_id: &BTreeMap<entity::Id, String>,
    note_indexes_by_id: &BTreeMap<String, usize>,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let EntityDefs {
        cast,
        places,
        paths,
        stories,
        ..
    } = entity_defs;
    let all_start_values = start::list_values(cast, places, paths, stories, world_def);
    for start_values in all_start_values {
        let (file, key_prefix) = match &start_values.entity_id {
            entity::Id::World => (world::FILE, String::new()),
            entity::Id::Path(id) => {
                let index = paths.def_index_by_path_id[id];
                (map::FILE, format!("paths[{index}]."))
            }
            entity_id => (files_by_entity_id[entity_id].as_str(), String::new()),
        };
        let pack_entry = PackEntry { file, key_prefix };
        diagnostics.extend(find_unknown_place(
            entity_defs,
            start_values.place_id,
            &pack_entry,
        ));
        diagnostics.extend(find_bad_items(items, &start_values, &pack_entry));
        diagnostics.extend(find_bad_flags(entity_defs, &start_values, &pack_entry));
        diagnostics.extend(find_bad_meter_bases(
            entity_defs,
            &start_values,
            &pack_entry,
        ));
    }
    for (id, note) in &world_def.notes {
        let pack_entry = PackEntry {
            file: world::FILE,
            key_prefix: format!("notes[{}].", note_indexes_by_id[id]),
        };
        diagnostics.extend(find_unknown_to_ids(entity_defs, note, &pack_entry));
        let place_id = note.place_id.as_ref();
        diagnostics.extend(find_unknown_place(entity_defs, place_id, &pack_entry));
    }
    diagnostics
}

/// The entry of a pack file that holds the start fields under check.
struct PackEntry<'d> {
    file: &'d str,
    /// What a key path to one of its fields starts with, such as `paths[0].`.
    key_prefix: String,
}

impl PackEntry<'_> {
    fn refuse(&self, key: &str, message: String, hint: &str) -> Diagnostic {
        Diagnostic::schema_error(self.file, &message, hint).at_key_path(self.build_key_path(key))
    }

    fn build_key_path(&self, key: &str) -> String {
        format!("{}{key}", self.key_prefix)
    }
}

/// A `place` that is not a place.
fn find_unknown_place(
    entity_defs: &EntityDefs,
    place_id: Option<&PlaceId>,
    pack_entry: &PackEntry,
) -> Option<Diagnostic> {
    let place_id = place_id.filter(|id| !entity_defs.places.contains_key(*id))?;
    let message = format!("place names '{place_id}', which is not a place");
    Some(pack_entry.refuse("place", message, "name a place from world/places"))
}

/// Items that do not exist or have count 0.
fn find_bad_items(
    items: &BTreeMap<String, pack_defs::item::Def>,
    start_values: &start::Values,
    pack_entry: &PackEntry,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (item_id, count) in start_values.item_counts.into_iter().flatten() {
        let key = format!("items.{item_id}");
        if *count == 0 {
            let message = format!("item '{item_id}' has count 0");
            let hint = "set the count to 1 or more, or drop the item";
            diagnostics.push(pack_entry.refuse(&key, message, hint));
        }
        if !items.contains_key(item_id) {
            let key_path = pack_entry.build_key_path(&key);
            diagnostics.push(refuse_unknown_item(pack_entry.file, item_id, &key_path));
        }
    }
    diagnostics
}

/// `busy`, a flag listed twice, and a flag a path cannot carry.
fn find_bad_flags(
    entity_defs: &EntityDefs,
    start_values: &start::Values,
    pack_entry: &PackEntry,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut seen_flag_ids = BTreeSet::new();
    for (index, flag_id) in start_values.flag_ids.iter().enumerate() {
        let key = format!("flags[{index}]");
        if !seen_flag_ids.insert(flag_id) {
            let message = format!("flag '{flag_id}' is listed twice");
            diagnostics.push(pack_entry.refuse(&key, message, "keep one"));
        } else if let Err(error) = compile::check_flag_id(flag_id) {
            diagnostics.push(pack_entry.refuse(&key, error.message, "drop it"));
        } else if let entity::Id::Path(path_id) = &start_values.entity_id {
            let of = Object::Path(path_id.clone());
            let reason = entity_defs.find_flag_not_carried_reason(&of, flag_id, TargetKind::None);
            diagnostics.extend(reason.map(|reason| {
                let message = format!("path:{path_id} names flag '{flag_id}', but {reason}");
                pack_entry.refuse(&key, message, "list only open, on a path with an if")
            }));
        }
    }
    diagnostics
}

/// Bases of a meter that is not one every actor carries, or that this entity does not carry, and
/// bases outside `min` and `base_cap`.
fn find_bad_meter_bases(
    entity_defs: &EntityDefs,
    start_values: &start::Values,
    pack_entry: &PackEntry,
) -> Vec<Diagnostic> {
    let entity_id = &start_values.entity_id;
    let mut diagnostics = Vec::new();
    for (meter_id, base) in start_values.meter_bases {
        let def = meter::get_def(
            entity_defs.meters,
            entity_defs.world_meters,
            entity_id,
            meter_id,
        );
        let (message, hint) = match def.filter(|def| def.entity_id.is_none()) {
            None => (
                format!("meter_bases names '{meter_id}', but {entity_id} carries no such meter from rules/meters.yaml"),
                "name a meter from rules/meters.yaml on a cast member, or set base in the meter's own row",
            ),
            Some(def) if !meter::is_storable(def, *base, 0) => (
                format!("meter_bases sets '{meter_id}' to {base}, outside min and base_cap"),
                "set it between min and base_cap",
            ),
            Some(_) => continue,
        };
        diagnostics.push(pack_entry.refuse(&format!("meter_bases.{meter_id}"), message, hint));
    }
    diagnostics
}

/// Ids in a note's `to` that are not in the cast.
fn find_unknown_to_ids(
    entity_defs: &EntityDefs,
    note: &pack_defs::world::Note,
    pack_entry: &PackEntry,
) -> Vec<Diagnostic> {
    let to_ids = note.to_ids.iter().enumerate();
    let unknown_ids = to_ids.filter(|(_, id)| !entity_defs.cast.contains_key(*id));
    let refuse = |(index, id)| {
        let message = format!("to names '{id}', which is not a cast member");
        pack_entry.refuse(&format!("to[{index}]"), message, "name a cast id")
    };
    unknown_ids.map(refuse).collect()
}
