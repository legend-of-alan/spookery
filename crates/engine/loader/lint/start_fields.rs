//! Lints on start fields: the places, items, flags, meter bases and notes entities start with.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::entity;
use crate::loader::lint::entity_defs::EntityDefs;
use crate::loader::lint::refuse_unknown_item;
use crate::loader::rule_list::compile;
use crate::loader::{map, world};
use crate::pack_defs::entity::PlaceId;
use crate::pack_defs::grammar::Object;
use crate::pack_defs::rule::TargetKind;
use crate::pack_defs::PackDefs;
use crate::rules::meter;

/// The refusals of every start field in `defs`. `files_by_entity_id` holds each
/// actor's, place's and story's file.
pub(in crate::loader) fn run(
    defs: &PackDefs,
    files_by_entity_id: &BTreeMap<entity::Id, String>,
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
    for entity_start in list_entity_starts(defs) {
        let (file, key_prefix) = match &entity_start.entity_id {
            entity::Id::World => (world::FILE, String::new()),
            entity::Id::Path(id) => {
                let index = defs.paths.def_index_by_path_id[id];
                (map::FILE, format!("paths[{index}]."))
            }
            entity_id => (files_by_entity_id[entity_id].as_str(), String::new()),
        };
        let mut push_refusal = |key: String, message: String, hint: &str| {
            let key_path = format!("{key_prefix}{key}");
            diagnostics.push(Diagnostic::schema_error(file, &message, hint).at_key_path(key_path));
        };
        check_flags(&entity_defs, &entity_start, &mut push_refusal);
        check_meter_bases(defs, &entity_start, &mut push_refusal);
        diagnostics.extend(find_bad_items(defs, &entity_start, file));
    }
    for (id, def) in &defs.cast {
        let file = &files_by_entity_id[&entity::Id::Actor(id.clone())];
        diagnostics.extend(find_unknown_place(defs, file, "place", &def.place_id));
    }
    diagnostics.extend(find_bad_notes(defs));
    diagnostics
}

/// The refusals of the notes in `world/world.yaml` that name no cast member or no place.
fn find_bad_notes(defs: &PackDefs) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (id, note) in &defs.world.notes {
        for to_id in (note.to_ids.iter()).filter(|to_id| !defs.cast.contains_key(*to_id)) {
            let message = format!("to names '{to_id}', which is not a cast member");
            diagnostics.push(
                Diagnostic::schema_error(world::FILE, &message, "name a cast id")
                    .at_key_path(format!("notes.{id}.to")),
            );
        }
        diagnostics.extend(note.place_id.as_ref().and_then(|place_id| {
            find_unknown_place(defs, world::FILE, &format!("notes.{id}.place"), place_id)
        }));
    }
    diagnostics
}

/// What one entity starts with, whatever its kind.
pub(super) struct EntityStart<'d> {
    entity_id: entity::Id,
    pub(super) flag_ids: &'d [String],
    /// `None` on a kind that carries no items.
    item_counts: Option<&'d BTreeMap<String, u32>>,
    meter_bases: &'d BTreeMap<String, i64>,
}

/// The start fields of every cast member, place, path and story, and of the world.
pub(super) fn list_entity_starts(defs: &PackDefs) -> impl Iterator<Item = EntityStart<'_>> {
    let cast = defs.cast.iter().map(|(id, def)| EntityStart {
        entity_id: entity::Id::Actor(id.clone()),
        flag_ids: &def.flag_ids,
        item_counts: Some(&def.item_counts),
        meter_bases: &def.meter_bases,
    });
    let places = defs.places.iter().map(|(id, def)| EntityStart {
        entity_id: entity::Id::Place(id.clone()),
        flag_ids: &def.flag_ids,
        item_counts: Some(&def.item_counts),
        meter_bases: &def.meter_bases,
    });
    let paths = defs.paths.iter().map(|def| EntityStart {
        entity_id: entity::Id::Path(def.id.clone()),
        flag_ids: &def.flag_ids,
        item_counts: None,
        meter_bases: &def.meter_bases,
    });
    let stories = defs.stories.iter().map(|(id, def)| EntityStart {
        entity_id: entity::Id::Story(id.clone()),
        flag_ids: &def.flag_ids,
        item_counts: None,
        meter_bases: &def.meter_bases,
    });
    let world = EntityStart {
        entity_id: entity::Id::World,
        flag_ids: &defs.world.flag_ids,
        item_counts: None,
        meter_bases: &defs.world.meter_bases,
    };
    (cast.chain(places).chain(paths).chain(stories)).chain([world])
}

/// The refusals of the items that do not exist or have count 0.
fn find_bad_items(defs: &PackDefs, entity_start: &EntityStart, file: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (item_id, count) in entity_start.item_counts.into_iter().flatten() {
        let key_path = format!("items.{item_id}");
        if *count == 0 {
            let message = format!("item '{item_id}' has count 0");
            let hint = "set the count to 1 or more, or drop the item";
            diagnostics.push(Diagnostic::schema_error(file, &message, hint).at_key_path(&key_path));
        }
        if !defs.items.contains_key(item_id) {
            diagnostics.push(refuse_unknown_item(file, item_id, &key_path));
        }
    }
    diagnostics
}

/// Refuses `busy`, a flag listed twice, and a flag a path cannot carry.
fn check_flags(
    entity_defs: &EntityDefs,
    entity_start: &EntityStart,
    push_refusal: &mut impl FnMut(String, String, &str),
) {
    let entity_id = &entity_start.entity_id;
    let mut seen_flag_ids = BTreeSet::new();
    for (index, flag_id) in entity_start.flag_ids.iter().enumerate() {
        let key = format!("flags[{index}]");
        if !seen_flag_ids.insert(flag_id) {
            let message = format!("flag '{flag_id}' is listed twice");
            push_refusal(key, message, "keep one");
        } else if let Err(error) = compile::check_flag_id(flag_id) {
            push_refusal(key, error.message, "drop it");
        } else if let entity::Id::Path(path_id) = entity_id {
            let of = Object::Path(path_id.clone());
            let reason = entity_defs.find_flag_not_carried_reason(&of, flag_id, TargetKind::None);
            if let Some(reason) = reason {
                let message = format!("{entity_id} names flag '{flag_id}', but {reason}");
                push_refusal(key, message, "list only open, on a path with an if");
            }
        }
    }
}

/// Refuses a base of a meter that is not one every actor carries, or that this entity does not
/// carry, and a base outside `min` and `base_cap`.
fn check_meter_bases(
    defs: &PackDefs,
    entity_start: &EntityStart,
    push_refusal: &mut impl FnMut(String, String, &str),
) {
    let entity_id = &entity_start.entity_id;
    for (meter_id, base) in entity_start.meter_bases {
        let key = format!("meter_bases.{meter_id}");
        let def = (defs.get_meter_def(entity_id, meter_id)).filter(|def| def.entity_id.is_none());
        match def {
            None => push_refusal(
                key,
                format!(
                    "meter_bases names '{meter_id}', but {entity_id} carries no such meter from rules/meters.yaml"
                ),
                "name a meter from rules/meters.yaml on a cast member, or set base in the meter's own row",
            ),
            Some(def) if !meter::is_storable(def, *base, 0) => push_refusal(
                key,
                format!("meter_bases sets '{meter_id}' to {base}, outside min and base_cap"),
                "set it between min and base_cap",
            ),
            Some(_) => {}
        }
    }
}

/// The refusal of `place_id` at `key_path` when it is not a place.
fn find_unknown_place(
    defs: &PackDefs,
    file: &str,
    key_path: &str,
    place_id: &PlaceId,
) -> Option<Diagnostic> {
    (!defs.places.contains_key(place_id)).then(|| {
        let message = format!("place names '{place_id}', which is not a place");
        Diagnostic::schema_error(file, &message, "name a place from world/places")
            .at_key_path(key_path)
    })
}
