//! The save against the pack: the check that refuses a save the pack cannot run, and what the
//! pack no longer gives or newly adds.

use crate::diagnostic::Diagnostic;
use crate::game::ecs::{self, Component as _};
use crate::game::entity::component::{self, Meter, Modifier};
use crate::game::pack_defs::entity;
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::loader::lint::refuse_unknown_item;
use crate::rules::{meter, modifier};

use super::FILE;

/// Check the save against the pack without changing it. Refuse a save that does not list the world
/// in `entity_ids`, every id there the pack lacks and, before round 1, every id the pack defines
/// that is not there, every component on an entity of a kind that cannot have it or that does not
/// exist, every actor without a control type or a position, every carried meter with no row, every
/// actor in an area or on a path that does not exist, every meter, item and equipment the pack
/// does not define, every meter outside its rules, every modifier the pack no longer gives that
/// meter, and every empty id or zero count.
pub(crate) fn check(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    has_round: bool,
) -> Result<(), Vec<Diagnostic>> {
    let reader = world.reader();
    if !reader.contains(&entity::Id::World) {
        let diagnostic = Diagnostic::schema_error(
            FILE,
            "entity_ids does not list world",
            "run spook migrate before round 1, or restore the file after it",
        );
        return Err(vec![diagnostic.at_key_path("entity_ids")]);
    }
    let mut diagnostics = diagnose_entity_ids(defs, world, has_round);
    diagnostics.extend(diagnose_store::<component::ControlType>(reader));
    diagnostics.extend(diagnose_store::<component::Position>(reader));
    diagnostics.extend(diagnose_store::<component::Equipment>(reader));
    diagnostics.extend(diagnose_store::<component::Visit>(reader));
    diagnostics.extend(diagnose_store::<component::Act>(reader));
    diagnostics.extend(diagnose_store::<component::Item>(reader));
    diagnostics.extend(diagnose_store::<Meter>(reader));
    diagnostics.extend(diagnose_store::<Modifier>(reader));
    diagnostics.extend(diagnose_store::<component::Flag>(reader));
    diagnostics.extend(diagnose_store::<component::Note>(reader));
    let mut report_missing_row = |store_id: &str, entity_id: &entity::Id, component_name: &str| {
        let message = format!("{} has no {component_name}", render_entity(entity_id));
        let hint = format!("give every actor a {component_name}");
        let diagnostic = Diagnostic::schema_error(FILE, &message, &hint);
        diagnostics.push(diagnostic.at_key_path(format!("{store_id}.{entity_id}")));
    };
    let actor_ids = (reader.entity_ids().iter()).filter(|id| id.kind() == entity::Kind::Actor);
    for entity_id in actor_ids {
        if (reader.get::<component::ControlType>(entity_id).get()).is_none() {
            report_missing_row(component::ControlType::STORE_ID, entity_id, "control type");
        }
        if reader.get::<component::Position>(entity_id).get().is_none() {
            report_missing_row(component::Position::STORE_ID, entity_id, "position");
        }
    }
    for meter in find_added_meters(defs, world) {
        let entity_text = render_entity(&meter.entity_id);
        let message = format!("{entity_text} has no row for meter '{}'", meter.id);
        let hint = "run spook migrate to add the row";
        let key_path = format!("meters.{}.{}", meter.entity_id, meter.id);
        diagnostics.push(Diagnostic::schema_error(FILE, &message, hint).at_key_path(key_path));
    }
    for (entity_id, position) in reader.query::<&component::Position>().iter() {
        if let Some(position) = position
            .get()
            .filter(|position| !position.exists(defs, reader))
        {
            let message = format!(
                "{} is at '{position}', which does not exist",
                render_entity(entity_id)
            );
            let diagnostic = Diagnostic::schema_error(FILE, &message, "move the actor to an area");
            diagnostics.push(diagnostic.at_key_path(format!("positions.{entity_id}")));
        }
    }
    for meter in find_stale_meters(defs, world) {
        let message = format!(
            "{} lists meter '{}', which the pack does not give it",
            render_entity(&meter.entity_id),
            meter.id
        );
        let hint = "run spook migrate to drop the meter";
        let key_path = format!("meters.{}.{}", meter.entity_id, meter.id);
        diagnostics.push(Diagnostic::schema_error(FILE, &message, hint).at_key_path(key_path));
    }
    for (entity_id, meter_id, meter) in list_saved_meters(world) {
        let def = defs.get_meter_def(entity_id, meter_id);
        if def.is_some_and(|def| !meter::is_storable(def, meter.base, meter.offset)) {
            let message = format!(
                "{} meter '{meter_id}' is outside the rules",
                render_entity(entity_id)
            );
            let hint = "set base and offset so the stored pair fits the meter";
            let key_path = format!("meters.{entity_id}.{meter_id}");
            diagnostics.push(Diagnostic::schema_error(FILE, &message, hint).at_key_path(key_path));
        }
    }
    for (entity_id, modifier_id, modifier) in find_stale_modifiers(defs, world) {
        let message = format!(
            "{} holds modifier '{modifier_id}' on meter '{}', which the pack does not define",
            render_entity(entity_id),
            modifier.meter_id
        );
        let diagnostic =
            Diagnostic::schema_error(FILE, &message, "run spook migrate to drop the modifier");
        diagnostics.push(diagnostic.at_key_path(format!("modifiers.{entity_id}.{modifier_id}")));
    }
    let items = reader.query::<&component::Item>();
    for (entity_id, item_id, count) in items.iter().flat_map(|(_, items)| items.iter_with_id()) {
        let entity_text = render_entity(entity_id);
        let key_path = format!("items.{entity_id}.{item_id}");
        if item_id.is_empty() {
            let message = format!("{entity_text} lists an empty item id");
            let hint = "give the item a non-empty id";
            diagnostics.push(
                Diagnostic::schema_error(FILE, &message, hint)
                    .at_key_path(format!("items.{entity_id}")),
            );
        }
        if *count == 0 {
            let message = format!("{entity_text} lists item '{item_id}' with a count of 0");
            let hint = "omit an item that is not there";
            let diagnostic = Diagnostic::schema_error(FILE, &message, hint);
            diagnostics.push(diagnostic.at_key_path(&key_path));
        }
        if !defs.items.contains_key(item_id) {
            diagnostics.push(refuse_unknown_item(FILE, item_id, &key_path));
        }
    }
    let equipment_query = reader.query::<&component::Equipment>();
    for (entity_id, slot_id, item_id) in
        (equipment_query.iter()).flat_map(|(_, equipment)| equipment.iter_with_id())
    {
        let entity_text = render_entity(entity_id);
        let key_path = format!("equipment.{entity_id}.{slot_id}");
        let Some(item) = defs.items.get(item_id) else {
            diagnostics.push(refuse_unknown_item(FILE, item_id, &key_path));
            continue;
        };
        let (message, hint) = if item
            .equipment_slot
            .is_none_or(|slot| slot.as_str() != slot_id)
        {
            (
                format!("{entity_text} has '{item_id}' in slot '{slot_id}', which is not its slot"),
                "use the equipment_slot its item file names, or clear the row",
            )
        } else if !reader.get::<component::Item>(entity_id).contains(item_id) {
            (
                format!("{entity_text} has '{item_id}' equipped without holding it"),
                "put the item in items or clear the row",
            )
        } else {
            continue;
        };
        diagnostics.push(Diagnostic::schema_error(FILE, &message, hint).at_key_path(key_path));
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Every id in `entity_ids` the pack lacks, and before round 1 every id the pack defines that is
/// not there.
fn diagnose_entity_ids(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    has_round: bool,
) -> Vec<Diagnostic> {
    let (entity_def_ids, entity_ids) = (defs.list_entity_def_ids(), world.reader().entity_ids());
    let build_diagnostic = |entity_id: &entity::Id, message_end: &str| {
        let message = format!("{} {message_end}", render_entity(entity_id));
        Diagnostic::schema_error(FILE, &message, "run spook migrate")
            .at_key_path(format!("entity_ids.{entity_id}"))
    };
    let unknown_ids = entity_ids.difference(&entity_def_ids);
    let mut diagnostics: Vec<Diagnostic> = unknown_ids
        .map(|id| build_diagnostic(id, "is in entity_ids, but the pack does not define it"))
        .collect();
    if !has_round {
        let missing_ids = entity_def_ids.difference(entity_ids);
        diagnostics.extend(missing_ids.map(|id| build_diagnostic(id, "is not in entity_ids")));
    }
    diagnostics
}

/// Every entity in `C`'s store that cannot have `C`: its kind is not one of `C::KINDS`, or it does
/// not exist.
fn diagnose_store<C: ecs::Component<State = Save>>(
    reader: ecs::Reader<'_, Save>,
) -> Vec<Diagnostic> {
    let store_id = C::STORE_ID;
    let mut diagnostics = Vec::new();
    for (entity_id, _) in reader.query::<&C>().iter() {
        let entity_text = render_entity(entity_id);
        let (message, hint) = if !C::KINDS.contains(&entity_id.kind()) {
            (
                format!("{entity_text} cannot have {store_id}"),
                "remove the row from the save",
            )
        } else if !reader.contains(entity_id) {
            (
                format!("{entity_text} has {store_id} but is not in entity_ids"),
                "remove the row from the save",
            )
        } else {
            continue;
        };
        let diagnostic = Diagnostic::schema_error(FILE, &message, hint);
        diagnostics.push(diagnostic.at_key_path(format!("{store_id}.{entity_id}")));
    }
    diagnostics
}

/// The entity, as a save error names it.
fn render_entity(entity_id: &entity::Id) -> String {
    match entity_id {
        entity::Id::Actor(id) => format!("actor '{id}'"),
        entity::Id::World => "the world".to_string(),
        _ => entity_id.to_string(),
    }
}

/// One meter an entity lists that the pack no longer gives it.
pub(crate) struct StaleMeter {
    pub(crate) id: String,
    pub(crate) entity_id: entity::Id,
}

/// One meter the pack gives an entity that the save has no row for, and the base it starts at.
pub(crate) struct AddedMeter {
    pub(crate) id: String,
    pub(crate) entity_id: entity::Id,
    pub(crate) base: i64,
}

/// Meters an entity lists that the pack no longer gives it.
pub(crate) fn find_stale_meters(defs: &PackDefs, world: &ecs::World<Save>) -> Vec<StaleMeter> {
    list_saved_meters(world)
        .filter(|(entity_id, id, _)| defs.get_meter_def(entity_id, id).is_none())
        .map(|(entity_id, id, _)| StaleMeter {
            id: id.to_string(),
            entity_id: entity_id.clone(),
        })
        .collect()
}

/// Each modifier that the pack no longer defines, or now defines on another meter: the entity,
/// the modifier id and the modifier as the save holds it.
pub(crate) fn find_stale_modifiers<'w>(
    defs: &PackDefs,
    world: &'w ecs::World<Save>,
) -> Vec<(&'w entity::Id, &'w str, &'w Modifier)> {
    let modifiers = world.reader().query::<&Modifier>();
    (modifiers.iter())
        .flat_map(|(_, modifiers)| modifiers.iter_with_id())
        .filter(|(_, id, modifier)| !modifier::is_defined(&defs.modifiers, id, modifier))
        .collect()
}

/// Each meter an entity carries and the save has no row for, at its def's `base`. An
/// entity the pack no longer defines is left out.
pub(crate) fn find_added_meters(defs: &PackDefs, world: &ecs::World<Save>) -> Vec<AddedMeter> {
    let mut added_meters = Vec::new();
    for entity_id in defs
        .list_entity_def_ids()
        .intersection(world.reader().entity_ids())
    {
        let meters = world.reader().get::<Meter>(entity_id);
        let carried = defs.list_carried_meters(entity_id);
        added_meters.extend(carried.filter(|(id, _)| !meters.contains(id)).map(
            |(meter_id, def)| AddedMeter {
                id: meter_id.clone(),
                entity_id: entity_id.clone(),
                base: def.base,
            },
        ));
    }
    added_meters
}

/// Every meter the save lists, with the entity that holds it.
fn list_saved_meters(
    world: &ecs::World<Save>,
) -> impl Iterator<Item = (&entity::Id, &str, &Meter)> {
    let meters = world.reader().query::<&Meter>();
    (meters.iter()).flat_map(|(_, meters)| meters.iter_with_id())
}
