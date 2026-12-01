//! Lints on start fields: the places, items, flags, meter bases and notes entities start with.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::entity;
use crate::loader::lint::entity_defs::EntityDefs;
use crate::loader::lint::refuse_unknown_item;
use crate::loader::rule_list::compile;
use crate::loader::{map, world};
use crate::pack_defs;
use crate::pack_defs::entity::PlaceId;
use crate::pack_defs::grammar::Object;
use crate::pack_defs::rule::TargetKind;
use crate::pack_defs::PackDefs;
use crate::rules::meter;

/// The refusals of every start field in `defs`. `files_by_entity_id` holds each actor's, place's
/// and story's file, and `note_indexes_by_id` each note's index in `world/world.yaml`.
pub(in crate::loader) fn run(
    defs: &PackDefs,
    files_by_entity_id: &BTreeMap<entity::Id, String>,
    note_indexes_by_id: &BTreeMap<String, usize>,
) -> Vec<Diagnostic> {
    let entity_defs = EntityDefs {
        meters: &defs.meters,
        world_meters: &defs.world_meters,
        cast: &defs.cast,
        places: &defs.places,
        paths: &defs.paths,
        stories: &defs.stories,
    };
    let mut diagnostics = Vec::new();
    for start_values in list_start_values(defs) {
        let (file, key_prefix) = match &start_values.entity_id {
            entity::Id::World => (world::FILE, String::new()),
            entity::Id::Path(id) => {
                let index = defs.paths.def_index_by_path_id[id];
                (map::FILE, format!("paths[{index}]."))
            }
            entity_id => (files_by_entity_id[entity_id].as_str(), String::new()),
        };
        let pack_entry = PackEntry { file, key_prefix };
        diagnostics.extend(find_unknown_place(defs, start_values.place_id, &pack_entry));
        diagnostics.extend(find_bad_items(defs, &start_values, &pack_entry));
        diagnostics.extend(find_bad_flags(&entity_defs, &start_values, &pack_entry));
        diagnostics.extend(find_bad_meter_bases(defs, &start_values, &pack_entry));
    }
    for (id, note) in &defs.world.notes {
        let pack_entry = PackEntry {
            file: world::FILE,
            key_prefix: format!("notes[{}].", note_indexes_by_id[id]),
        };
        diagnostics.extend(find_unknown_to_ids(defs, note, &pack_entry));
        diagnostics.extend(find_unknown_place(
            defs,
            note.place_id.as_ref(),
            &pack_entry,
        ));
    }
    diagnostics
}

/// What one entity starts with, whatever its kind.
pub(super) struct StartValues<'d> {
    entity_id: entity::Id,
    /// `None` on a kind that has no place.
    place_id: Option<&'d PlaceId>,
    pub(super) flag_ids: &'d [String],
    /// `None` on a kind that carries no items.
    item_counts: Option<&'d BTreeMap<String, u32>>,
    meter_bases: &'d BTreeMap<String, i64>,
}

/// The start fields of every cast member, place, path and story, and of the world.
pub(super) fn list_start_values(defs: &PackDefs) -> impl Iterator<Item = StartValues<'_>> {
    let cast = defs.cast.iter().map(|(id, def)| StartValues {
        entity_id: entity::Id::Actor(id.clone()),
        flag_ids: &def.flag_ids,
        place_id: Some(&def.place_id),
        item_counts: Some(&def.item_counts),
        meter_bases: &def.meter_bases,
    });
    let places = defs.places.iter().map(|(id, def)| StartValues {
        entity_id: entity::Id::Place(id.clone()),
        flag_ids: &def.flag_ids,
        place_id: None,
        item_counts: Some(&def.item_counts),
        meter_bases: &def.meter_bases,
    });
    let paths = defs.paths.iter().map(|def| StartValues {
        entity_id: entity::Id::Path(def.id.clone()),
        flag_ids: &def.flag_ids,
        place_id: None,
        item_counts: None,
        meter_bases: &def.meter_bases,
    });
    let stories = defs.stories.iter().map(|(id, def)| StartValues {
        entity_id: entity::Id::Story(id.clone()),
        flag_ids: &def.flag_ids,
        place_id: None,
        item_counts: None,
        meter_bases: &def.meter_bases,
    });
    let world = StartValues {
        entity_id: entity::Id::World,
        flag_ids: &defs.world.flag_ids,
        place_id: None,
        item_counts: None,
        meter_bases: &defs.world.meter_bases,
    };
    (cast.chain(places).chain(paths).chain(stories)).chain([world])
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
    defs: &PackDefs,
    place_id: Option<&PlaceId>,
    pack_entry: &PackEntry,
) -> Option<Diagnostic> {
    let place_id = place_id.filter(|id| !defs.places.contains_key(*id))?;
    let message = format!("place names '{place_id}', which is not a place");
    Some(pack_entry.refuse("place", message, "name a place from world/places"))
}

/// Items that do not exist or have count 0.
fn find_bad_items(
    defs: &PackDefs,
    start_values: &StartValues,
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
        if !defs.items.contains_key(item_id) {
            let key_path = pack_entry.build_key_path(&key);
            diagnostics.push(refuse_unknown_item(pack_entry.file, item_id, &key_path));
        }
    }
    diagnostics
}

/// `busy`, a flag listed twice, and a flag a path cannot carry.
fn find_bad_flags(
    entity_defs: &EntityDefs,
    start_values: &StartValues,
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
    defs: &PackDefs,
    start_values: &StartValues,
    pack_entry: &PackEntry,
) -> Vec<Diagnostic> {
    let entity_id = &start_values.entity_id;
    let mut diagnostics = Vec::new();
    for (meter_id, base) in start_values.meter_bases {
        let def = defs.get_meter_def(entity_id, meter_id);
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
    defs: &PackDefs,
    note: &pack_defs::world::Note,
    pack_entry: &PackEntry,
) -> Vec<Diagnostic> {
    let to_ids = note.to_ids.iter().enumerate();
    let unknown_ids = to_ids.filter(|(_, id)| !defs.cast.contains_key(*id));
    let refuse = |(index, id)| {
        let message = format!("to names '{id}', which is not a cast member");
        pack_entry.refuse(&format!("to[{index}]"), message, "name a cast id")
    };
    unknown_ids.map(refuse).collect()
}
