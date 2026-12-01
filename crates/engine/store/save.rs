//! Load, read, write, migrate and check the save.

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;
use serde_saphyr::SerializerOptions;

use crate::diagnostic::{self, diagnose_schema_tag, parse_file, Code, Diagnostic};
use crate::ecs;
use crate::entity;
use crate::game::component::{Meter, Modifier};
use crate::game::entity::globals;
use crate::game::{component, Save};
use crate::loader;
use crate::loader::lint::refuse_unknown_item;
use crate::pack_defs::entity::ActorId;
use crate::pack_defs::PackDefs;
use crate::rules::{meter, modifier};
use crate::store;
use crate::store::journal;
use crate::store::records::{self, DroppedMeter, MigrateRecord};
use crate::Reason;

pub(crate) const FILE: &str = "state/save.yaml";

fn build_emit_options() -> SerializerOptions {
    serde_saphyr::ser_options! {
        indent_step: 2,
        compact_list_indent: false,
        anchor_generator: None,
        min_fold_chars: usize::MAX,
        folded_wrap_chars: usize::MAX,
        tagged_enums: false,
        prefer_block_scalars: false,
        quote_all: false,
        yaml_12: false,
    }
}

/// Reads a save. A save from older rules, even one with a field these rules dropped, such as
/// `presence`, is refused as `RULES_REV_MISMATCH`.
pub fn parse(text: &str) -> Result<Save, Vec<Diagnostic>> {
    if let Some(diagnostic) = diagnose_schema_tag(text, crate::diagnostic::SAVE_SCHEMA, FILE) {
        return Err(vec![diagnostic]);
    }
    #[derive(Deserialize)]
    struct RulesProbe {
        #[serde(default)]
        rules_rev: u64,
    }
    if let Ok(probe) = serde_saphyr::from_str::<RulesProbe>(text) {
        if store::check_rules_rev(probe.rules_rev).is_err() {
            return Err(vec![build_rules_rev_diagnostic(text)]);
        }
    }
    parse_file(FILE, text, false)
}

pub fn emit(save: &Save) -> Result<String, Reason> {
    let text = serde_saphyr::to_string_with_options(save, build_emit_options())
        .map_err(|_| Reason::Schema)?;
    Ok(ensure_trailing_lf(text))
}

fn build_rules_rev_diagnostic(text: &str) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(
        FILE,
        Reason::RulesRevMismatch,
        "this save was written by different rules",
        "start a fresh save",
    )
    .at_key_path("rules_rev");
    diagnostic = diagnostic.at_file_location(diagnostic::find_nth(text, "rules_rev:", 0));
    diagnostic
}

fn ensure_trailing_lf(mut text: String) -> String {
    while text.ends_with('\n') {
        text.pop();
    }
    text.push('\n');
    text
}

/// Every meter the save lists, with the actor, place, story or world that holds it.
fn find_saved_meters(world: &ecs::World<Save>) -> impl Iterator<Item = (entity::Id, &str, &Meter)> {
    let actors = world.actors().query::<&Meter>();
    let places = world.places().query::<&Meter>();
    let stories = world.stories().query::<&Meter>();
    let globals = world.globals().query::<&Meter>();
    let actors = (actors.iter().flat_map(|entry| entry.iter_with_id()))
        .map(|(id, key, meter)| (entity::Id::Actor(id.clone()), key, meter));
    let places = (places.iter().flat_map(|entry| entry.iter_with_id()))
        .map(|(id, key, meter)| (entity::Id::Place(id.clone()), key, meter));
    let stories = (stories.iter().flat_map(|entry| entry.iter_with_id()))
        .map(|(id, key, meter)| (entity::Id::Story(id.clone()), key, meter));
    let globals = (globals.iter().flat_map(|entry| entry.iter_with_id()))
        .map(|(_, key, meter)| (entity::Id::Global, key, meter));
    actors.chain(places).chain(stories).chain(globals)
}

/// Every flag key the save lists, on any actor, place, path, story or the world.
pub(crate) fn find_saved_flags(world: &ecs::World<Save>) -> BTreeSet<&str> {
    let actors = world.actors().query::<&component::Flag>();
    let places = world.places().query::<&component::Flag>();
    let paths = world.paths().query::<&component::Flag>();
    let stories = world.stories().query::<&component::Flag>();
    let globals = world.globals().query::<&component::Flag>();
    let keys = (actors.iter().flat_map(|flags| flags.iter()))
        .chain(places.iter().flat_map(|flags| flags.iter()))
        .chain(paths.iter().flat_map(|flags| flags.iter()))
        .chain(stories.iter().flat_map(|flags| flags.iter()))
        .chain(globals.iter().flat_map(|flags| flags.iter()));
    keys.map(|(key, ())| key).collect()
}

/// Meters an actor, place, story or the world lists that the pack no longer gives it.
pub(crate) fn find_stale_meters(defs: &PackDefs, world: &ecs::World<Save>) -> Vec<DroppedMeter> {
    find_saved_meters(world)
        .filter(|(entity_id, id, _)| defs.get_meter_def(entity_id.as_ref(), id).is_none())
        .map(|(entity_id, id, _)| DroppedMeter {
            id: id.to_string(),
            entity_id,
        })
        .collect()
}

/// Each actor's modifiers that the pack no longer defines, or now defines on another meter:
/// the actor, the modifier id and the modifier as the save holds it.
pub(crate) fn find_stale_modifiers<'w>(
    defs: &PackDefs,
    world: &'w ecs::World<Save>,
) -> Vec<(&'w ActorId, &'w str, &'w Modifier)> {
    let actors = world.actors().query::<&Modifier>();
    let modifiers = actors.iter().flat_map(|entry| entry.iter_with_id());
    modifiers
        .filter(|(_, id, modifier)| !modifier::is_defined(&defs.modifiers, id, modifier))
        .collect()
}

/// Migrate a save as `record` says, through the writers a round uses: take the dropped modifiers
/// off every actor and each dropped meter off its entity, then stamp the record's `pack_rev_after`
/// and `state_rev_after`. A meter an entity holds keeps its value, and one it has no row for reads
/// the pack's base. Live migrate and replay both call this. It does not touch the disk, and it
/// reads no hash or chain from the record.
pub(crate) fn migrate(world: &mut ecs::World<Save>, record: &MigrateRecord) -> Result<(), Reason> {
    let actors = world.actors().query::<&Modifier>();
    let modifiers = actors.iter().flat_map(|entry| entry.iter_with_id());
    let dropped =
        modifiers.filter(|(_, id, _)| record.dropped_modifiers.iter().any(|drop| drop == id));
    let dropped: Vec<(ActorId, String)> =
        (dropped.map(|(actor, id, _)| (actor.clone(), id.to_string()))).collect();
    for (actor, id) in &dropped {
        (world.actors_mut().get_mut::<Modifier>(actor)).set(id, None)?;
    }
    for meter in &record.dropped_meters {
        let meter_id = &meter.id;
        match &meter.entity_id {
            entity::Id::Actor(id) => (world.actors_mut().get_mut::<Meter>(id)).set(meter_id, None),
            entity::Id::Place(id) => (world.places_mut().get_mut::<Meter>(id)).set(meter_id, None),
            entity::Id::Path(id) => (world.paths_mut().get_mut::<Meter>(id)).set(meter_id, None),
            entity::Id::Story(id) => (world.stories_mut().get_mut::<Meter>(id)).set(meter_id, None),
            entity::Id::Global => {
                (world.globals_mut().get_mut::<Meter>(&globals::Id)).set(meter_id, None)
            }
        }?;
    }
    world.set_pack_rev(record.pack_rev_after.clone());
    world.set_state_rev(record.state_rev_after);
    world.accept();
    Ok(())
}

/// Check the save against the pack without changing it. Refuse every component on an actor with no
/// control type, every actor the cast lacks, every actor without a place, every actor in a place
/// or on a path the pack lacks, every meter, item and wielded slot the pack does not define,
/// every meter outside its rules, every modifier the pack no longer gives that meter, and every
/// empty id or zero count.
pub(crate) fn check(defs: &PackDefs, world: &ecs::World<Save>) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let actors = world.actors();
    let ids_by_store = actors.list_ids_by_store();
    let lacking = ids_by_store.iter().filter(|(_, id)| !actors.contains(id));
    for (store, id) in lacking {
        let message = format!("actor '{id}' has {store} but no control type");
        let hint = "give the actor a control type under actors.control_type";
        let diagnostic = Diagnostic::schema_error(FILE, &message, hint);
        diagnostics.push(diagnostic.at_key_path(format!("actors.{store}.{id}")));
    }
    for id in actors.query::<ActorId>().iter() {
        if !defs.cast.contains_key(id) {
            let message = format!("actor '{id}' is not a cast member");
            let hint = "add a cast file with this id, or remove the actor from the save";
            diagnostics.push(
                Diagnostic::schema_error(FILE, &message, hint)
                    .at_key_path(format!("actors.control_type.{id}")),
            );
        }
        if !ids_by_store.contains(&("place", id)) {
            let message = format!("actor '{id}' has a control type but no place");
            let diagnostic = Diagnostic::schema_error(FILE, &message, "give every actor a place");
            diagnostics.push(diagnostic.at_key_path(format!("actors.place.{id}")));
        }
    }
    for (id, position) in actors.query::<(ActorId, &component::Place)>().iter() {
        if !position.is_known(defs) {
            let message =
                format!("actor '{id}' is at '{position}', which the pack does not define");
            let diagnostic = Diagnostic::schema_error(FILE, &message, "move the actor to a place");
            diagnostics.push(diagnostic.at_key_path(format!("actors.place.{id}")));
        }
    }
    for meter in find_stale_meters(defs, world) {
        let message = format!(
            "lists meter '{}', which the pack does not give it",
            meter.id
        );
        let hint = "run spook migrate to drop the meter";
        diagnostics.push(build_meter_error(
            &meter.entity_id,
            &meter.id,
            &message,
            hint,
        ));
    }
    for (entity_id, meter_id, meter) in find_saved_meters(world) {
        let def = defs.get_meter_def(entity_id.as_ref(), meter_id);
        if def.is_some_and(|def| !meter::is_storable(def, meter.base, meter.offset)) {
            let message = format!("meter '{meter_id}' is outside the rules");
            let hint = "set base and offset so the stored pair fits the meter";
            diagnostics.push(build_meter_error(&entity_id, meter_id, &message, hint));
        }
    }
    for (actor_id, modifier_id, modifier) in find_stale_modifiers(defs, world) {
        let message = format!(
            "actor '{actor_id}' holds modifier '{modifier_id}' on meter '{}', which the pack does not define",
            modifier.meter_id
        );
        let diagnostic =
            Diagnostic::schema_error(FILE, &message, "run spook migrate to drop the modifier");
        diagnostics
            .push(diagnostic.at_key_path(format!("actors.modifiers.{actor_id}.{modifier_id}")));
    }
    let actor_items = actors.query::<&component::Item>();
    let actor_items: Vec<_> = actor_items
        .iter()
        .flat_map(|entry| entry.iter_with_id())
        .collect();
    for &(id, item, count) in &actor_items {
        if item.is_empty() {
            diagnostics.push(
                Diagnostic::schema_error(
                    FILE,
                    &format!("actor '{id}' lists an empty item id"),
                    "give the item a non-empty id",
                )
                .at_key_path(format!("actors.items.{id}")),
            );
        }
        if *count == 0 {
            diagnostics.push(
                Diagnostic::schema_error(
                    FILE,
                    &format!("actor '{id}' lists item '{item}' with a count of 0"),
                    "omit an item the actor does not hold",
                )
                .at_key_path(format!("actors.items.{id}.{item}")),
            );
        }
    }
    let place_items = world.places().query::<&component::Item>();
    let place_items: Vec<_> = place_items
        .iter()
        .flat_map(|entry| entry.iter_with_id())
        .collect();
    for &(place, item, count) in &place_items {
        if *count == 0 {
            diagnostics.push(
                Diagnostic::schema_error(
                    FILE,
                    &format!("place '{place}' lists item '{item}' with a count of 0"),
                    "omit an item that is not there",
                )
                .at_key_path(format!("places.items.{place}.{item}")),
            );
        }
    }
    for (actor_id, item_id, _) in actor_items {
        if !defs.items.contains_key(item_id) {
            let path = format!("actors.items.{actor_id}.{item_id}");
            diagnostics.push(refuse_unknown_item(FILE, item_id, &path));
        }
    }
    for (actor_id, item_id) in actors.query::<(ActorId, &component::WieldedItem)>().iter() {
        if !defs.items.contains_key(item_id) {
            diagnostics.push(refuse_unknown_item(
                FILE,
                item_id,
                &format!("actors.wielded.{actor_id}"),
            ));
        } else if !defs
            .items
            .get(item_id)
            .is_some_and(|item| item.tags.iter().any(|tag| tag == "weapon"))
        {
            diagnostics.push(
                Diagnostic::schema_error(
                    FILE,
                    &format!("actor '{actor_id}' wields '{item_id}', which is not a weapon"),
                    "wield an item tagged weapon, or leave the slot empty",
                )
                .at_key_path(format!("actors.wielded.{actor_id}")),
            );
        } else if !actors.get::<component::Item>(actor_id).contains(item_id) {
            diagnostics.push(
                Diagnostic::schema_error(
                    FILE,
                    &format!("actor '{actor_id}' wields '{item_id}' without holding it"),
                    "put the item in items or clear wielded",
                )
                .at_key_path(format!("actors.wielded.{actor_id}")),
            );
        }
    }
    for (place_id, item_id, _) in place_items {
        if !defs.items.contains_key(item_id) {
            let path = format!("places.items.{place_id}.{item_id}");
            diagnostics.push(refuse_unknown_item(FILE, item_id, &path));
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// A save error on meter `key` of `entity_id`, at the meter's key path: the entity, then
/// `message`.
fn build_meter_error(entity_id: &entity::Id, key: &str, message: &str, hint: &str) -> Diagnostic {
    let (entity_text, key_path) = match entity_id {
        entity::Id::Actor(id) => (format!("actor '{id}'"), format!("actors.meters.{id}")),
        entity::Id::Place(id) => (entity_id.to_string(), format!("places.meters.{id}")),
        entity::Id::Path(id) => (entity_id.to_string(), format!("paths.{id}")),
        entity::Id::Story(id) => (entity_id.to_string(), format!("stories.meters.{id}")),
        entity::Id::Global => ("the world".to_string(), "world.meters".to_string()),
    };
    let diagnostic = Diagnostic::schema_error(FILE, &format!("{entity_text} {message}"), hint);
    diagnostic.at_key_path(format!("{key_path}.{key}"))
}

/// Hash of the newest migrate in `live` past the checkpoint, or the save's own hash.
fn find_tip_pack_rev<'rec>(live: &'rec [records::Record], save: &'rec Save) -> &'rec str {
    live.iter()
        .rev()
        .filter(|entry| entry.state_rev_after() > save.state_rev)
        .find_map(|entry| match entry {
            records::Record::Migrate(record) => Some(record.pack_rev_after.as_str()),
            _ => None,
        })
        .unwrap_or(&save.pack_rev)
}

/// `Some` when the pack files are not the journal tip's hash.
fn find_rev_mismatch(root: &Path, tip_pack_rev: &str, bytes: &[u8]) -> Option<Diagnostic> {
    match loader::hash(root) {
        Ok(rev) if tip_pack_rev != rev => {
            let mut diagnostic = Diagnostic::error(
                FILE,
                Reason::PackRevMismatch,
                "pack_rev does not match the pack hash",
                "run spook migrate to store the current hash",
            )
            .at_key_path("pack_rev");
            if let Ok(text) = std::str::from_utf8(bytes) {
                diagnostic =
                    diagnostic.at_file_location(diagnostic::find_nth(text, "pack_rev:", 0));
            }
            Some(diagnostic)
        }
        Ok(_) => None,
        Err(_) => Some(
            Diagnostic::error(
                FILE,
                Reason::Schema,
                "the pack files could not be hashed",
                "check that world/, cast/, and rules/ are readable",
            )
            .at_key_path("pack_rev"),
        ),
    }
}

/// The on-disk save is a checkpoint. Later live records still have to be replayed.
fn has_later_records(live: &[records::Record], save: &Save) -> bool {
    live.iter().any(|entry| match entry {
        records::Record::Checkpoint(_) => false,
        _ => entry.state_rev_after() > save.state_rev,
    })
}

/// The save in `bytes`, or every diagnostic for it. A hand edit is refused unless a later
/// migrate record accepted it. A checkpoint save is not the tip, so only a save that no
/// record continues is checked against `defs`.
pub(crate) fn load(
    root: &Path,
    defs: Option<&PackDefs>,
    bytes: &[u8],
) -> Result<Save, Vec<Diagnostic>> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        vec![
            Diagnostic::schema_error(FILE, "this file is not UTF-8 text", "save it as UTF-8")
                .at_key_path("schema"),
        ]
    })?;
    let mut save = parse(text)?;
    let live = journal::read_live_records(root).unwrap_or_default();
    let mut diagnostics = diagnose_text(&save, bytes);
    if let Some(diagnostic) = find_rev_mismatch(root, find_tip_pack_rev(&live, &save), bytes) {
        diagnostics.insert(0, diagnostic);
    }
    let migrate_follows = live.iter().any(|entry| {
        matches!(entry, records::Record::Migrate(_)) && entry.state_rev_after() > save.state_rev
    });
    let has_later = has_later_records(&live, &save);
    let is_hand_edit = |diagnostic: &Diagnostic| diagnostic.code == Code::Error(Reason::HandEdit);
    if migrate_follows {
        diagnostics.retain(|diagnostic| !is_hand_edit(diagnostic));
    } else if !diagnostics.iter().any(is_hand_edit) {
        match journal::edits_latest_checkpoint_ref(root, save.state_rev, bytes) {
            Ok(false) => {}
            Ok(true) => diagnostics.push(
                Diagnostic::error(
                    FILE,
                    Reason::HandEdit,
                    "this save differs from the latest checkpoint it claims",
                    "restore the file, or run spook migrate to keep the edit if no round follows it",
                )
                .at_key_path("save"),
            ),
            Err(err) => diagnostics.push(
                Diagnostic::error(
                    journal::LATEST_CHECKPOINT_REF,
                    err.reason,
                    "the latest checkpoint could not be read",
                    &format!("check that {} is readable", journal::LATEST_CHECKPOINT_REF),
                )
                .at_key_path("schema"),
            ),
        }
    }
    if let Some(defs) = defs.filter(|_| !has_later) {
        let world = ecs::World::new(save);
        if let Err(more) = check(defs, &world) {
            diagnostics.extend(more);
        }
        save = world.into_inner();
    }
    if diagnostics.is_empty() {
        Ok(save)
    } else {
        Err(diagnostics)
    }
}

/// The reserved actor id `world` in the save, and a save that is not its own canonical text.
fn diagnose_text(save: &Save, bytes: &[u8]) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let saved = serde_json::to_value(save).unwrap_or_default();
    if saved["actors"]["control_type"].get("world").is_some() {
        let diagnostic =
            Diagnostic::schema_error(FILE, "actor id world is reserved", "rename that actor");
        diagnostics.push(diagnostic.at_key_path("actors.world"));
    }
    match emit(save) {
        Ok(emitted) if emitted.as_bytes() != bytes => {
            let line = std::str::from_utf8(bytes).ok().and_then(|live| {
                find_first_diverged_line(live, &emitted).map(|(line_no, _)| line_no)
            });
            let mut diagnostic = Diagnostic::error(
                FILE,
                Reason::HandEdit,
                "this save does not match the canonical text",
                "run spook migrate to keep the edit, or restore the file",
            );
            diagnostic = match line {
                Some(line) => diagnostic.at_line(line, None),
                None => diagnostic.at_key_path("save"),
            };
            diagnostics.push(diagnostic);
        }
        Ok(_) => {}
        Err(_) => diagnostics.push(
            Diagnostic::error(
                FILE,
                Reason::Schema,
                "the save could not be written back as YAML",
                "fix the values so they match the save format",
            )
            .at_key_path("save"),
        ),
    }
    diagnostics
}

/// First 1-based line number and line text from `live` that differs from `expected`.
pub(crate) fn find_first_diverged_line(live: &str, expected: &str) -> Option<(u32, String)> {
    for (index, (left, right)) in live.lines().zip(expected.lines()).enumerate() {
        if left != right {
            return Some(((index + 1) as u32, left.to_string()));
        }
    }
    let live_count = live.lines().count();
    let expected_count = expected.lines().count();
    if live_count != expected_count {
        let number = live_count.min(expected_count) + 1;
        let line = live
            .lines()
            .nth(number - 1)
            .or_else(|| expected.lines().nth(number - 1))
            .unwrap_or("")
            .to_string();
        return Some((number as u32, line));
    }
    if live.as_bytes() != expected.as_bytes() {
        return Some((1, live.lines().next().unwrap_or("").to_string()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn docks_now_round_trips_through_emitter() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/packs/docks/state/save.yaml");
        let original = fs::read_to_string(&path).unwrap();
        let empty = "globals:
  meters: {}
  flags: []
";
        let with_globals = "globals:
  meters:
    dawn:
      base: 4
      offset: -1
    tide:
      base: 9
      offset: 0
  flags:
    - gate_locked
    - rang
";
        assert!(original.contains(empty));
        for text in [original.clone(), original.replace(empty, with_globals)] {
            let save = parse(&text).unwrap();
            let emitted = emit(&save).unwrap();
            assert_eq!(emitted, text);
        }
    }
}
