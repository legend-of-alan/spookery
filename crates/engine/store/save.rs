//! Load, read, write, migrate and check the save.

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;
use serde_saphyr::SerializerOptions;

use crate::diagnostic::{self, diagnose_schema_tag, parse_file, Code, Diagnostic};
use crate::ecs;
use crate::entity;
use crate::game::component::{Meter, Modifier};
use crate::game::{component, Save};
use crate::loader;
use crate::loader::lint::refuse_unknown_item;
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

/// Every meter the save lists, with the entity that holds it.
fn list_saved_meters(
    world: &ecs::World<Save>,
) -> impl Iterator<Item = (&entity::Id, &str, &Meter)> {
    let meters = world.reader().query::<&Meter>();
    (meters.iter()).flat_map(|(_, meters)| meters.iter_with_id())
}

/// Every flag id the save lists, on any entity.
pub(crate) fn list_saved_flag_ids(world: &ecs::World<Save>) -> BTreeSet<&str> {
    let flags = world.reader().query::<&component::Flag>();
    let flag_ids = (flags.iter()).flat_map(|(_, flags)| flags.iter());
    flag_ids.map(|(flag_id, ())| flag_id).collect()
}

/// Meters an entity lists that the pack no longer gives it.
pub(crate) fn find_stale_meters(defs: &PackDefs, world: &ecs::World<Save>) -> Vec<DroppedMeter> {
    list_saved_meters(world)
        .filter(|(entity_id, id, _)| defs.get_meter_def(entity_id, id).is_none())
        .map(|(entity_id, id, _)| DroppedMeter {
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

/// Migrate a save as `record` says, through the writers a round uses: take the dropped modifiers
/// off every entity and each dropped meter off its entity, then stamp the record's
/// `pack_rev_after` and `state_rev_after`. A meter an entity holds keeps its value, and one it has
/// no row for reads the pack's base. Live migrate and replay both call this. It does not touch the
/// disk, and it reads no hash or chain from the record.
pub(crate) fn migrate(
    world: &mut ecs::Writer<'_, Save>,
    record: &MigrateRecord,
) -> Result<(), Reason> {
    let modifiers = world.reader().query::<&Modifier>();
    let dropped: Vec<(entity::Id, String)> = (modifiers.iter())
        .flat_map(|(_, modifiers)| modifiers.iter_with_id())
        .filter(|(_, id, _)| {
            record
                .dropped_modifier_ids
                .iter()
                .any(|dropped_id| dropped_id == id)
        })
        .map(|(entity_id, id, _)| (entity_id.clone(), id.to_string()))
        .collect();
    for (entity_id, id) in &dropped {
        (world.get_mut::<Modifier>(entity_id)).set(id, None)?;
    }
    for meter in &record.dropped_meters {
        (world.get_mut::<Meter>(&meter.entity_id)).set(&meter.id, None)?;
    }
    world.set_pack_rev(record.pack_rev_after.clone());
    world.set_state_rev(record.state_rev_after);
    world.accept();
    Ok(())
}

/// Check the save against the pack without changing it. Refuse every component on an entity of a
/// kind that cannot have it or on an actor with no control type, every actor the cast lacks, every
/// actor without a position, every actor in a place or on a path the pack lacks, every meter, item
/// and wielded slot the pack does not define, every meter outside its rules, every modifier the
/// pack no longer gives that meter, and every empty id or zero count.
pub(crate) fn check(defs: &PackDefs, world: &ecs::World<Save>) -> Result<(), Vec<Diagnostic>> {
    let reader = world.reader();
    let mut diagnostics = Vec::new();
    diagnostics.extend(check_store::<component::ControlType>(reader));
    diagnostics.extend(check_store::<component::Position>(reader));
    diagnostics.extend(check_store::<component::WieldedItem>(reader));
    diagnostics.extend(check_store::<component::Visit>(reader));
    diagnostics.extend(check_store::<component::Act>(reader));
    diagnostics.extend(check_store::<component::Item>(reader));
    diagnostics.extend(check_store::<Meter>(reader));
    diagnostics.extend(check_store::<Modifier>(reader));
    diagnostics.extend(check_store::<component::Flag>(reader));
    diagnostics.extend(check_store::<component::Note>(reader));
    for (entity_id, _) in reader.query::<&component::ControlType>().iter() {
        let entity::Id::Actor(id) = entity_id else {
            continue;
        };
        if !defs.cast.contains_key(id) {
            let message = format!("actor '{id}' is not a cast member");
            let hint = "add a cast file with this id, or remove the actor from the save";
            diagnostics.push(
                Diagnostic::schema_error(FILE, &message, hint)
                    .at_key_path(format!("control_types.{id}")),
            );
        }
        if reader.get::<component::Position>(entity_id).get().is_none() {
            let message = format!("actor '{id}' has a control type but no position");
            let hint = "give every actor a position";
            let diagnostic = Diagnostic::schema_error(FILE, &message, hint);
            diagnostics.push(diagnostic.at_key_path(format!("positions.{id}")));
        }
    }
    for (entity_id, position) in reader.query::<&component::Position>().iter() {
        if let Some(position) = position.get().filter(|position| !position.is_known(defs)) {
            let message = format!(
                "{} is at '{position}', which the pack does not define",
                render_entity(entity_id)
            );
            let diagnostic = Diagnostic::schema_error(FILE, &message, "move the actor to a place");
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
    for (entity_id, wielded_item) in reader.query::<&component::WieldedItem>().iter() {
        let Some(item_id) = wielded_item.get() else {
            continue;
        };
        let entity_text = render_entity(entity_id);
        let key_path = format!("wielded_item_ids.{entity_id}");
        let Some(item) = defs.items.get(item_id) else {
            diagnostics.push(refuse_unknown_item(FILE, item_id, &key_path));
            continue;
        };
        let (message, hint) = if !item.tags.iter().any(|tag| tag == "weapon") {
            (
                format!("{entity_text} wields '{item_id}', which is not a weapon"),
                "wield an item tagged weapon, or leave the slot empty",
            )
        } else if !reader.get::<component::Item>(entity_id).contains(item_id) {
            (
                format!("{entity_text} wields '{item_id}' without holding it"),
                "put the item in items or clear wielded_item_ids",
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

/// Every entity in `C`'s store that cannot have `C`: its kind is not one of `C::KINDS`, or it is
/// an actor with no control type.
fn check_store<C: ecs::Component<State = Save>>(reader: ecs::Reader<'_, Save>) -> Vec<Diagnostic> {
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
                format!("{entity_text} has {store_id} but no control type"),
                "give the actor a control type under control_types",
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
    if saved["control_types"].get("world").is_some() {
        let diagnostic =
            Diagnostic::schema_error(FILE, "actor id world is reserved", "rename that actor");
        diagnostics.push(diagnostic.at_key_path("control_types.world"));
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
        let empty = "flags: {}
";
        let with_flags = "flags:
  mira:
    - wary
  \"place:docks_shop\":
    - lit
  \"path:docks_shop.stairs\":
    - open
  \"story:tale\":
    - told
  world:
    - gate_locked
    - rang
";
        assert!(original.contains(empty));
        for text in [original.clone(), original.replace(empty, with_flags)] {
            let save = parse(&text).unwrap();
            let emitted = emit(&save).unwrap();
            assert_eq!(emitted, text);
        }
    }
}
