//! Lints on start fields: the areas, items, flags, meter bases and notes entities start with.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, AreaId};
use crate::game::pack_defs::start;
use crate::loader::lint::entity_defs::EntityDefs;
use crate::loader::lint::refuse_unknown_item;
use crate::loader::rule_list::compiler;
use crate::loader::world;
use crate::rules::meter;

/// The refusals of every start field in `entity_defs` and `world_def`, with `items` the pack's
/// items. `files_by_entity_id` holds each actor's and story's file, and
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
        areas,
        stories,
        ..
    } = entity_defs;
    let build_pack_entry = |entity_id: &entity::Id| PackEntry {
        file: match entity_id {
            entity::Id::Area(area_id) => &areas[area_id].file,
            _ => files_by_entity_id
                .get(entity_id)
                .map_or(world::FILE, String::as_str),
        },
        key_prefix: String::new(),
    };
    for start_values in start::list_values(cast, areas, stories, world_def) {
        let pack_entry = build_pack_entry(&start_values.entity_id);
        diagnostics.extend(find_bad_flags(start_values.flag_ids, &pack_entry));
        diagnostics.extend(find_bad_meter_bases(
            entity_defs,
            &start_values,
            &pack_entry,
        ));
    }
    for (id, actor) in *cast {
        let pack_entry = build_pack_entry(&entity::Id::Actor(id.clone()));
        diagnostics.extend(find_unknown_area(entity_defs, &actor.area_id, &pack_entry));
        for (item_id, count) in &actor.item_counts {
            let key = format!("items.{item_id}");
            diagnostics.extend(find_bad_item(items, &key, item_id, *count, &pack_entry));
        }
    }
    for (id, area) in *areas {
        let pack_entry = build_pack_entry(&entity::Id::Area(id.clone()));
        for ((_, item_id), count) in &area.floor_item_counts {
            diagnostics.extend(find_bad_item(items, "items", item_id, *count, &pack_entry));
        }
    }
    for (id, note) in &world_def.notes {
        let pack_entry = PackEntry {
            file: world::FILE,
            key_prefix: format!("notes[{}].", note_indexes_by_id[id]),
        };
        diagnostics.extend(find_unknown_to_ids(entity_defs, note, &pack_entry));
        let unknown_area = (note.area_id.as_ref())
            .and_then(|area_id| find_unknown_area(entity_defs, area_id, &pack_entry));
        diagnostics.extend(unknown_area);
    }
    diagnostics
}

/// The entry of a pack file that holds the start fields under check.
struct PackEntry<'d> {
    file: &'d str,
    /// What a key path to one of its fields starts with, such as `notes[0].`.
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

/// An `area` that is not an area.
fn find_unknown_area(
    entity_defs: &EntityDefs,
    area_id: &AreaId,
    pack_entry: &PackEntry,
) -> Option<Diagnostic> {
    let is_unknown = !entity_defs.areas.contains_key(area_id);
    let message = format!("area names '{area_id}', which is not an area");
    is_unknown.then(|| pack_entry.refuse("area", message, "name an area from world/areas"))
}

/// What is wrong with starting with `count` of `item_id`: a count of 0, or no such item.
fn find_bad_item(
    items: &BTreeMap<String, pack_defs::item::Def>,
    key: &str,
    item_id: &str,
    count: u32,
    pack_entry: &PackEntry,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    if count == 0 {
        let message = format!("item '{item_id}' has count 0");
        let hint = "set the count to 1 or more, or drop the item";
        diagnostics.push(pack_entry.refuse(key, message, hint));
    }
    if !items.contains_key(item_id) {
        let key_path = pack_entry.build_key_path(key);
        diagnostics.push(refuse_unknown_item(pack_entry.file, item_id, &key_path));
    }
    diagnostics
}

/// `busy`, and a flag listed twice.
fn find_bad_flags(flag_ids: &[String], pack_entry: &PackEntry) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut seen_flag_ids = BTreeSet::new();
    for (index, flag_id) in flag_ids.iter().enumerate() {
        let key = format!("flags[{index}]");
        if !seen_flag_ids.insert(flag_id) {
            let message = format!("flag '{flag_id}' is listed twice");
            diagnostics.push(pack_entry.refuse(&key, message, "keep one"));
        } else if let Err(error) = compiler::check_flag_id(flag_id) {
            diagnostics.push(pack_entry.refuse(&key, error.message, "drop it"));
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
