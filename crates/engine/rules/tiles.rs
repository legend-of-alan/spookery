//! Tiles as rules use them: who stands where, one step, where an arrival lands, distance and a
//! clear line.

use std::collections::BTreeSet;

use spookery_protocol::{CollisionLayer, Rotation};

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::grid::{Grid, Position};
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::intent::Target;
use crate::rules::context::Context;
use crate::Reason;

/// The area and the tile `actor` stands on, or for `target` the tile the player names in the
/// acting actor's area. `None` when a target names neither, or a tile out of bounds.
pub(crate) fn resolve_area_position<'a>(
    context: &Context<'_, 'a>,
    actor: &'a pack_defs::grammar::Actor,
) -> Result<Option<(&'a AreaId, Position)>, Reason> {
    let actor_id = match (actor, &context.intent.target) {
        (pack_defs::grammar::Actor::Target, Target::Tile(position)) => {
            let area_id = context.resolve_actor_area_id()?;
            let is_in_bounds = get_grid(context.defs, area_id)?.get(*position).is_some();
            return Ok(is_in_bounds.then_some((area_id, *position)));
        }
        (pack_defs::grammar::Actor::Target, Target::Actor(actor_id)) => actor_id,
        (pack_defs::grammar::Actor::Target, _) => return Ok(None),
        _ => actor.resolve_actor_id(context)?,
    };
    Ok(get_area_position(context.world, actor_id))
}

/// The area and the tile the save has `actor_id` on.
pub(crate) fn get_area_position<'w>(
    world: &'w ecs::World<Save>,
    actor_id: &ActorId,
) -> Option<(&'w AreaId, Position)> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    let reader = world.reader();
    let area_id = reader.get::<component::Area>(&entity_id).get()?;
    let transform = reader.get::<component::Transform>(&entity_id).get()?;
    Some((area_id, transform.position))
}

pub(crate) fn get_grid<'d>(defs: &'d PackDefs, area_id: &AreaId) -> Result<&'d Grid, Reason> {
    let area = defs.areas.get(area_id).ok_or(Reason::UnknownId)?;
    Ok(&area.grid)
}

/// `position` in `area_id` with its tile's elevation, which reads 0 where the pack has no tile.
pub(crate) fn build_position_with_elevation(
    defs: &PackDefs,
    area_id: &AreaId,
    position: Position,
) -> [i32; 3] {
    let tile = get_grid(defs, area_id)
        .ok()
        .and_then(|grid| grid.get(position));
    let [x, y] = position;
    [x, y, tile.map_or(0, |tile| tile.elevation.into())]
}

/// Where the actors in `area_id` stand, less `actor_id`.
fn collect_occupied_positions(
    world: &ecs::World<Save>,
    area_id: &AreaId,
    actor_id: &ActorId,
) -> BTreeSet<Position> {
    let others = (world.list_actor_ids_in(area_id).into_iter()).filter(|id| id != actor_id);
    others
        .filter_map(|id| Some(get_area_position(world, &id)?.1))
        .collect()
}

/// Whether `actor_id` can step from where they stand onto `to`, and the way they face after it.
/// `to` is adjacent, walkable, unoccupied, no higher than `max_climb` above their tile, and not past
/// two blocked corners.
pub(crate) fn check_step(
    context: &Context,
    actor_id: &ActorId,
    to: Position,
) -> Result<Rotation, Reason> {
    let (area_id, from) = get_area_position(context.world, actor_id).ok_or(Reason::UnknownId)?;
    let grid = get_grid(context.defs, area_id)?;
    check_walkable(grid, to)?;
    let rotation = match [to[0] - from[0], to[1] - from[1]] {
        [0, -1] => Rotation::N,
        [1, -1] => Rotation::Ne,
        [1, 0] => Rotation::E,
        [1, 1] => Rotation::Se,
        [0, 1] => Rotation::S,
        [-1, 1] => Rotation::Sw,
        [-1, 0] => Rotation::W,
        [-1, -1] => Rotation::Nw,
        _ => return Err(Reason::NotAdjacent),
    };
    let corners = [[from[0], to[1]], [to[0], from[1]]];
    if corners
        .iter()
        .all(|corner| *corner != from && *corner != to && !grid.is_walkable(*corner))
    {
        return Err(Reason::Blocked);
    }
    let get_elevation = |position| {
        grid.get(position)
            .map_or(0, |tile| i32::from(tile.elevation))
    };
    if get_elevation(to) - get_elevation(from) > i32::from(context.defs.world.max_climb) {
        return Err(Reason::TooSteep);
    }
    if collect_occupied_positions(context.world, area_id, actor_id).contains(&to) {
        return Err(Reason::Occupied);
    }
    Ok(rotation)
}

/// `OUT_OF_BOUNDS` or `BLOCKED` when no actor may stand at `position`.
pub(crate) fn check_walkable(grid: &Grid, position: Position) -> Result<(), Reason> {
    if grid.get(position).is_none() {
        return Err(Reason::OutOfBounds);
    }
    grid.is_walkable(position)
        .then_some(())
        .ok_or(Reason::Blocked)
}

/// The open tile of `area_id` nearest `near_position` for `actor_id` to arrive on. An open tile is
/// walkable and no other actor stands on it. Of tiles as near, or without a `near_position`, it is
/// the one with the lowest `y` and then `x`. `OCCUPIED` when the area has no open tile.
pub(crate) fn find_open_position(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
    area_id: &AreaId,
    near_position: Option<Position>,
) -> Result<Position, Reason> {
    let grid = get_grid(defs, area_id)?;
    let occupied = collect_occupied_positions(world, area_id, actor_id);
    let is_open = |position: &Position| grid.is_walkable(*position) && !occupied.contains(position);
    let position = match near_position {
        Some(near_position) if is_open(&near_position) => Some(near_position),
        Some(near_position) => (grid.list_positions().filter(is_open))
            .min_by_key(|position| compute_distance(near_position, *position)),
        None => grid.list_positions().find(is_open),
    };
    position.ok_or(Reason::Occupied)
}

/// Tiles between two positions, a diagonal step counting as one.
pub(crate) fn compute_distance(from: Position, to: Position) -> u32 {
    from[0].abs_diff(to[0]).max(from[1].abs_diff(to[1]))
}

/// Whether no tile the line between two tiles touches blocks `layer` or rises above it. The line
/// runs between eyes one above each end's tile, and the end tiles themselves never block. Both
/// ends are in bounds.
pub(crate) fn is_line_clear(
    grid: &Grid,
    from: Position,
    to: Position,
    layer: CollisionLayer,
) -> bool {
    let (start, end) = (from.min(to), from.max(to));
    let get_eye_elevation = |position| {
        grid.get(position)
            .map_or(1, |tile| i64::from(tile.elevation) + 1)
    };
    let (start_eye_elevation, end_eye_elevation) =
        (get_eye_elevation(start), get_eye_elevation(end));
    let [delta_x, delta_y] = [0, 1].map(|axis| i64::from(end[axis]) - i64::from(start[axis]));
    let steps = i64::from(compute_distance(start, end));
    let list_touched_y_offsets = |x: i32| {
        let (min_y_offset, max_y_offset) = (delta_y.min(0), delta_y.max(0));
        if delta_x == 0 {
            return min_y_offset..=max_y_offset;
        }
        let (doubled_line_offset, doubled_reach) = (
            2 * delta_y * i64::from(x - start[0]),
            delta_x + delta_y.abs(),
        );
        let first_touched_y_offset = -(doubled_reach - doubled_line_offset).div_euclid(2 * delta_x);
        let last_touched_y_offset = (doubled_reach + doubled_line_offset).div_euclid(2 * delta_x);
        min_y_offset.max(first_touched_y_offset)..=max_y_offset.min(last_touched_y_offset)
    };
    (start[0]..=end[0])
        .flat_map(|x| {
            list_touched_y_offsets(x).map(move |y_offset| [x, start[1] + y_offset as i32])
        })
        .filter(|position| *position != start && *position != end)
        .all(|position| {
            let steps_from_start = i64::from(compute_distance(start, position));
            grid.get(position).is_none_or(|tile| {
                let scaled_line_elevation = start_eye_elevation * (steps - steps_from_start)
                    + end_eye_elevation * steps_from_start;
                !tile.blocks(layer) && i64::from(tile.elevation) * steps <= scaled_line_elevation
            })
        })
}
