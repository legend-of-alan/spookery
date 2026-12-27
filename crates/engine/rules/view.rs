//! What one viewer is shown, and what the GM reads of one area and of the whole world.

pub(crate) mod text;
pub(crate) mod visibility;

use std::collections::BTreeMap;

use crate::game::ecs;
use crate::game::entity::component::{self, Meter, Note};
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::rules::habits;
use crate::rules::meter;
use crate::rules::spatial;
use crate::rules::travel;
use crate::Reason;
use spookery_protocol::{
    AreaActor, AreaSummary, AreaView, ExitView, ItemStack, MeterView, NoteView, Rotation,
    WorldAreaSummary, WorldView,
};

/// What one viewer is shown. Returned from the engine to the host, which renders it as
/// a player or GM view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub viewer_id: ActorId,
    /// The area the viewer is in, with the exits they see there.
    pub area: AreaSummary,
    /// The viewer's tile: its `x`, `y` and elevation.
    pub position: [i32; 3],
    pub rotation: Rotation,
    /// The prose of the viewer's area, from its area file.
    pub description: String,
    /// The actors in the viewer's area, the viewer included, in id order.
    pub actors: Vec<AreaActor>,
    pub notes: Vec<NoteView>,
    /// The items lying in the viewer's area.
    pub items: Vec<ItemStack>,
    pub items_carried: Vec<ItemStack>,
    /// Which of `items_carried` the viewer has equipped, by slot id.
    pub equipment: BTreeMap<String, String>,
    /// The viewer's own meters. A hidden meter is not here.
    pub meters: Vec<MeterView>,
    /// The world's meters. A hidden one is not here.
    pub world_meters: Vec<MeterView>,
    pub habit_ids: Vec<String>,
    /// The areas `area.exits` go to that the viewer's `map` knows, each with the exits the
    /// viewer saw there.
    pub nearby: Vec<AreaSummary>,
    /// What keeps the viewer busy and until when, or empty when they are free.
    pub busy: String,
}

pub(crate) fn build_by_id(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    viewer_id: &str,
) -> Result<View, Reason> {
    if viewer_id.is_empty()
        || viewer_id == "gm"
        || viewer_id.contains(':')
        || viewer_id.chars().any(char::is_whitespace)
    {
        return Err(Reason::UnscopedPerceive);
    }
    let id = ActorId::from(viewer_id);
    if !world.reader().contains(&entity::Id::Actor(id.clone())) {
        return Err(Reason::UnknownId);
    }
    build(defs, world, presence, &id)
}

pub(crate) fn build(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    viewer_id: &ActorId,
) -> Result<View, Reason> {
    let entity_id = entity::Id::Actor(viewer_id.clone());
    let reader = world.reader();
    let area_id = reader.get::<component::Area>(&entity_id).get();
    let area_id = area_id.ok_or(Reason::UnknownId)?;
    let actors = list_actors(defs, world, area_id)?;
    let viewer = actors.iter().find(|actor| actor.id == viewer_id.as_str());
    let viewer = viewer.ok_or(Reason::UnknownId)?;
    let (position, rotation) = (viewer.position, viewer.rotation);

    let mut notes = Vec::new();
    for (note_id, note) in world.reader().get::<Note>(&entity::Id::World).iter() {
        if !note.is_read_by(viewer_id, Some(area_id.as_str())) {
            continue;
        }
        notes.push(NoteView {
            id: note_id.to_string(),
            to_ids: note.to_ids.iter().map(ActorId::to_string).collect(),
            area_id: note.area_id.as_ref().map(AreaId::to_string),
            text: note.text.clone(),
        });
    }

    let items = list_floor_items(defs, world, area_id)?;
    let items_carried = (reader.get::<component::Item>(&entity_id).iter())
        .map(|(id, count)| build_item_stack(defs, id, *count, None))
        .collect::<Result<_, _>>()?;
    let equipment = (reader.get::<component::Equipment>(&entity_id).iter())
        .map(|(slot_id, item_id)| (slot_id.to_string(), item_id.clone()))
        .collect();

    let meters = list_shown_meters(defs, world, &entity_id);
    let world_meters = list_shown_meters(defs, world, &entity::Id::World);

    let habit_ids = if reader.get::<component::ControlType>(&entity_id).is_pc() {
        Vec::new()
    } else {
        habits::list_whose_if_holds(defs, world, presence, viewer_id)
    };
    let exits = travel::list_visible_exits(defs, world, presence, viewer_id, area_id);
    let is_past_an_exit = |area_id: &str| exits.iter().any(|exit| exit.area_id == area_id);
    let nearby = text::build_map(defs, world, presence, viewer_id, is_past_an_exit)?;
    let area_name = text::get_area_name(defs, area_id.as_str()).ok_or(Reason::UnknownId)?;
    let description = text::build_description(defs, area_id.as_str());
    let busy = text::build_busy(world, viewer_id).unwrap_or_default();

    Ok(View {
        viewer_id: viewer_id.clone(),
        area: AreaSummary {
            area_id: area_id.to_string(),
            name: area_name,
            exits,
        },
        position,
        rotation,
        description,
        actors,
        notes,
        items,
        items_carried,
        equipment,
        meters,
        world_meters,
        habit_ids,
        nearby,
        busy,
    })
}

/// The area `area_id` as it is, with every exit that exists there, for the GM. An id no
/// existing area has is `UNKNOWN_ID`.
pub(crate) fn build_area(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    area_id: &str,
) -> Result<AreaView, Reason> {
    let def = defs.areas.get(area_id).ok_or(Reason::UnknownId)?;
    let area_id = &AreaId::from(area_id);
    let entity_id = entity::Id::Area(area_id.clone());
    if !world.reader().contains(&entity_id) {
        return Err(Reason::UnknownId);
    }
    Ok(AreaView {
        area_id: area_id.to_string(),
        name: def.name.clone(),
        description: text::build_description(defs, area_id.as_str()),
        exits: list_gm_exits(defs, world, presence, area_id),
        actors: list_actors(defs, world, area_id)?,
        items: list_floor_items(defs, world, area_id)?,
        meters: list_shown_meters(defs, world, &entity_id),
        gm_notes: Some(def.gm_notes.as_str())
            .filter(|gm_notes| !gm_notes.trim().is_empty())
            .map(|gm_notes| gm_notes.chars().take(800).collect()),
    })
}

/// The world's meters and every existing area with its exits, for the GM.
pub(crate) fn build_world(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
) -> Result<WorldView, Reason> {
    let area_ids = (world.reader().entity_ids().iter()).filter_map(|id| match id {
        entity::Id::Area(area_id) => Some(area_id),
        _ => None,
    });
    let areas = area_ids.map(|id| {
        Ok(WorldAreaSummary {
            id: id.to_string(),
            name: text::get_area_name(defs, id.as_str()).ok_or(Reason::UnknownId)?,
            exits: list_gm_exits(defs, world, presence, id),
        })
    });
    Ok(WorldView {
        world_meters: list_shown_meters(defs, world, &entity::Id::World),
        areas: areas.collect::<Result<_, Reason>>()?,
    })
}

/// Every exit of `area_id` that exists, revealed to anyone or not.
fn list_gm_exits(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    area_id: &AreaId,
) -> Vec<ExitView> {
    travel::list_existing_exits(defs, world, area_id.as_str())
        .map(|exit| travel::build_exit_view(defs, world, presence, None, exit))
        .collect()
}

/// Each actor in `area_id` with its name, tile and rotation, in id order.
fn list_actors(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    area_id: &AreaId,
) -> Result<Vec<AreaActor>, Reason> {
    let actor_ids = world.list_actor_ids_in(area_id).into_iter();
    let actors = actor_ids.map(|actor_id| {
        let entity_id = entity::Id::Actor(actor_id.clone());
        let transform = (world.reader().get::<component::Transform>(&entity_id)).get()?;
        Some(AreaActor {
            id: actor_id.to_string(),
            name: defs.get_name(actor_id.as_str())?.to_string(),
            position: spatial::build_position_with_elevation(defs, area_id, transform.position),
            rotation: transform.rotation,
        })
    });
    actors.collect::<Option<_>>().ok_or(Reason::UnknownId)
}

/// Each item on the floor of `area_id`, with the tile it lies on.
fn list_floor_items(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    area_id: &AreaId,
) -> Result<Vec<ItemStack>, Reason> {
    let entity_id = entity::Id::Area(area_id.clone());
    (world
        .reader()
        .get::<component::FloorItem>(&entity_id)
        .iter())
    .map(|(position, id, count)| build_item_stack(defs, id, count, Some(position)))
    .collect()
}

fn build_item_stack(
    defs: &PackDefs,
    id: &str,
    count: u32,
    tile: Option<Position>,
) -> Result<ItemStack, Reason> {
    Ok(ItemStack {
        id: id.to_string(),
        count,
        tile,
        name: defs.get_name(id).ok_or(Reason::UnknownId)?.to_string(),
    })
}

/// The meters `entity_id` carries that are not hidden, in id order.
fn list_shown_meters(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    entity_id: &entity::Id,
) -> Vec<MeterView> {
    (world.reader().get::<Meter>(entity_id).iter())
        .filter_map(|(id, _)| {
            let def = defs
                .get_meter_def(entity_id, id)
                .filter(|def| !def.hidden)?;
            let value = meter::read_value(defs, world, entity_id, id).ok()?;
            Some(MeterView {
                id: id.to_string(),
                name: def.name.clone(),
                value,
                max: def.max,
            })
        })
        .collect()
}
