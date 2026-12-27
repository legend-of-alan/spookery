//! Lints on tiles: where actors start, exits lead, items lie and effects reach.

use std::collections::BTreeMap;

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, AreaId};
use crate::game::pack_defs::grid::{Grid, Position};
use crate::game::pack_defs::rule::{
    EffectTemplate, MoveTemplate, Rules, Scope, TeleportDestination,
};
use crate::loader::lint::entity_defs::EntityDefs;
use crate::rules::spatial::check_walkable;
use crate::Reason;

/// Each area no actor can stand in, each start, exit, arrival and entry tile no actor can stand
/// on, each exit to an area that does not exist, two cast members starting on one tile, and each
/// floor item, item effect and teleport outside its grid. `files_by_entity_id` holds each actor's
/// file.
pub(in crate::loader) fn run(
    entity_defs: &EntityDefs,
    rules: &Rules,
    files_by_entity_id: &BTreeMap<entity::Id, String>,
) -> Vec<Diagnostic> {
    let areas = entity_defs.areas;
    let mut diagnostics = Vec::new();
    for area in areas.values() {
        diagnostics.extend(find_bad_area_tiles(areas, area));
    }
    diagnostics.extend(find_bad_cast_positions(entity_defs, files_by_entity_id));
    diagnostics.extend(find_bad_effect_positions(areas, rules));
    diagnostics
}

fn find_bad_area_tiles(
    areas: &BTreeMap<AreaId, pack_defs::area::Def>,
    area: &pack_defs::area::Def,
) -> Vec<Diagnostic> {
    let grid = &area.grid;
    let mut diagnostics = Vec::new();
    let mut refuse = |key_path: String, message: String, hint: &str| {
        let diagnostic = Diagnostic::schema_error(&area.file, &message, hint);
        diagnostics.push(diagnostic.at_key_path(key_path));
    };
    if !grid
        .list_positions()
        .any(|position| grid.is_walkable(position))
    {
        let message = "every tile of the grid blocks movement".to_string();
        refuse("grid".into(), message, "leave a tile an actor can stand on");
    }
    if let Some(message) =
        (area.entry_position).and_then(|position| find_bad_standing_message(grid, position))
    {
        refuse("entry_tile".into(), message, STANDING_HINT);
    }
    for (index, exit) in area.exits.iter().enumerate() {
        if let Some(message) = find_bad_standing_message(grid, exit.position) {
            refuse(format!("exits[{index}].tile"), message, STANDING_HINT);
        }
        let Some(to_area) = areas.get(&exit.to_area_id) else {
            let message = format!(
                "exit '{}' names '{}', which is not an area",
                exit.id, exit.to_area_id
            );
            refuse(
                format!("exits[{index}].to_area"),
                message,
                "name an area from world/areas",
            );
            continue;
        };
        if let Some(message) = find_bad_standing_message(&to_area.grid, exit.to_position) {
            refuse(format!("exits[{index}].to_tile"), message, STANDING_HINT);
        }
    }
    for (position, item_id) in area.floor_item_counts.keys() {
        if let Some(message) = find_out_of_bounds_message(grid, *position) {
            refuse(
                "items".into(),
                format!("item '{item_id}': {message}"),
                BOUNDS_HINT,
            );
        }
    }
    diagnostics
}

fn find_bad_cast_positions(
    entity_defs: &EntityDefs,
    files_by_entity_id: &BTreeMap<entity::Id, String>,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut actor_ids_by_tile = BTreeMap::new();
    for (actor_id, actor) in entity_defs.cast {
        let Some(area) = entity_defs.areas.get(&actor.area_id) else {
            continue;
        };
        let [x, y] = actor.position;
        let earlier_actor_id = actor_ids_by_tile.insert((&actor.area_id, actor.position), actor_id);
        let shared_message = earlier_actor_id.map(|earlier_actor_id| {
            format!(
                "tile {x},{y} of '{}' is where '{earlier_actor_id}' starts",
                actor.area_id
            )
        });
        let message = find_bad_standing_message(&area.grid, actor.position).or(shared_message);
        diagnostics.extend(message.map(|message| {
            let file = &files_by_entity_id[&entity::Id::Actor(actor_id.clone())];
            Diagnostic::schema_error(file, &message, STANDING_HINT).at_key_path("position")
        }));
    }
    diagnostics
}

fn find_bad_effect_positions(
    areas: &BTreeMap<AreaId, pack_defs::area::Def>,
    rules: &Rules,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in rules.iter() {
        rule.visit_templates(|effect| {
            let message = match effect {
                EffectTemplate::Item {
                    of: pack_defs::grammar::Object::Area(area_id),
                    position: Some(position),
                    ..
                }
                | EffectTemplate::Move(MoveTemplate::Teleport {
                    to: TeleportDestination::Area(area_id, Some(position)),
                    ..
                }) => (areas.get(area_id))
                    .and_then(|area| find_out_of_bounds_message(&area.grid, *position)),
                EffectTemplate::Move(MoveTemplate::Teleport {
                    to: TeleportDestination::Here([x, y]),
                    ..
                }) => match (&rule.kind, &rule.scope) {
                    (pack_defs::rule::Kind::Verb { .. }, Scope::Area(area_id)) => {
                        let area = areas.get(area_id.as_str());
                        area.and_then(|area| find_bad_standing_message(&area.grid, [*x, *y]))
                    }
                    _ => {
                        let mut grids = areas.values().map(|area| &area.grid);
                        let is_in_some_grid = grids.any(|grid| grid.get([*x, *y]).is_some());
                        (!is_in_some_grid)
                            .then(|| format!("tile {x},{y} is outside every area's grid"))
                    }
                },
                _ => None,
            };
            diagnostics.extend(message.map(|message| {
                let message = format!("rule '{}': {message}", rule.local_id);
                Diagnostic::schema_error(&rule.file, &message, BOUNDS_HINT)
                    .at_key_path(format!("rules[{}]", rule.index))
            }));
        });
    }
    diagnostics
}

const STANDING_HINT: &str = "name a tile inside the grid that is free to stand on";
const BOUNDS_HINT: &str = "name a tile inside the area's grid";

/// Why no actor can stand on `position`, when none can.
fn find_bad_standing_message(grid: &Grid, position: Position) -> Option<String> {
    let [x, y] = position;
    match check_walkable(grid, position) {
        Err(Reason::Blocked) => Some(format!("tile {x},{y} blocks movement")),
        _ => find_out_of_bounds_message(grid, position),
    }
}

fn find_out_of_bounds_message(grid: &Grid, position: Position) -> Option<String> {
    let [x, y] = position;
    let is_outside = grid.get(position).is_none();
    is_outside.then(|| format!("tile {x},{y} is outside the grid"))
}
