//! What one viewer is shown, and what the GM reads of one place and of the whole world.

pub(crate) mod text;
pub(crate) mod visibility;

use std::collections::BTreeMap;

use crate::game::ecs;
use crate::game::entity::component::{self, Meter, Note};
use crate::game::pack_defs::entity::{self, ActorId, PlaceId};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::rules::habits;
use crate::rules::meter;
use crate::rules::travel;
use crate::Reason;
use spookery_protocol::{
    ItemStack, MeterView, NoteView, PlaceSummary, PlaceView, WorldPlaceSummary, WorldView,
};

/// What one viewer is shown. Returned from the engine to the host, which renders it as
/// a player or GM view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub viewer_id: ActorId,
    /// Where the viewer is, with the exits they see there.
    pub place: PlaceSummary,
    /// The prose of the viewer's place, from its place file.
    pub description: String,
    pub visible_actor_ids: Vec<ActorId>,
    pub actor_names: Vec<String>,
    pub notes: Vec<NoteView>,
    /// The items lying in the viewer's place.
    pub items: Vec<ItemStack>,
    pub items_carried: Vec<ItemStack>,
    /// Which of `items_carried` the viewer has equipped, by slot id.
    pub equipment: BTreeMap<String, String>,
    /// The viewer's own meters. A hidden meter is not here.
    pub meters: Vec<MeterView>,
    /// The world's meters. A hidden one is not here.
    pub world_meters: Vec<MeterView>,
    pub habit_ids: Vec<String>,
    /// The places `place.exits` go to that the viewer's `map` knows, each with the exits the
    /// viewer saw there.
    pub nearby: Vec<PlaceSummary>,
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
    let position = reader.get::<component::Position>(&entity_id).get();
    let position = position.ok_or(Reason::UnknownId)?;
    let (position_text, place_id) = (position.to_string(), position.place_id());
    let mut visible_actor_ids: Vec<ActorId> = world.list_actor_ids_at(&position_text);
    visible_actor_ids.sort();

    let mut notes = Vec::new();
    for (note_id, note) in world.reader().get::<Note>(&entity::Id::World).iter() {
        if !note.is_read_by(viewer_id, place_id.map(PlaceId::as_str)) {
            continue;
        }
        notes.push(NoteView {
            id: note_id.to_string(),
            to_ids: note.to_ids.iter().map(ActorId::to_string).collect(),
            place_id: note.place_id.as_ref().map(PlaceId::to_string),
            text: note.text.clone(),
        });
    }

    let items = match place_id {
        Some(id) => {
            let place_entity_id = entity::Id::Place(id.clone());
            build_item_stacks(defs, reader.get::<component::Item>(&place_entity_id).iter())?
        }
        None => Vec::new(),
    };
    let items_carried = build_item_stacks(defs, reader.get::<component::Item>(&entity_id).iter())?;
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
    let exits = travel::list_visible_exits(defs, world, viewer_id);
    let is_past_an_exit = |place_id: &str| exits.iter().any(|exit| exit.place_id == place_id);
    let nearby = text::build_map(defs, world, viewer_id, is_past_an_exit)?;
    let actor_names = list_actor_names(defs, &visible_actor_ids)?;
    let place_name = position.get_name(defs).ok_or(Reason::UnknownId)?;
    let description = place_id.map_or(String::new(), |id| {
        text::build_description(defs, id.as_str())
    });
    let busy = text::build_busy(defs, world, viewer_id).unwrap_or_default();

    Ok(View {
        viewer_id: viewer_id.clone(),
        place: PlaceSummary {
            place_id: position_text,
            name: place_name,
            exits,
        },
        description,
        visible_actor_ids,
        actor_names,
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

/// The place `place_id` as it is, with every exit that exists there, for the GM. An id no
/// existing place has is `UNKNOWN_ID`.
pub(crate) fn build_place(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    place_id: &str,
) -> Result<PlaceView, Reason> {
    let entity_id = entity::Id::Place(place_id.into());
    let reader = world.reader();
    if !reader.contains(&entity_id) {
        return Err(Reason::UnknownId);
    }
    let actor_ids = world.list_actor_ids_at(place_id);
    Ok(PlaceView {
        place_id: place_id.to_string(),
        name: text::get_place_name(defs, place_id).ok_or(Reason::UnknownId)?,
        description: text::build_description(defs, place_id),
        exits: travel::list_exit_summaries(defs, world, place_id),
        actor_names: list_actor_names(defs, &actor_ids)?,
        actor_ids: actor_ids.iter().map(ActorId::to_string).collect(),
        items: build_item_stacks(defs, reader.get::<component::Item>(&entity_id).iter())?,
        meters: list_shown_meters(defs, world, &entity_id),
        gm_notes: (defs.places.get(place_id))
            .map(|def| def.gm_notes.as_str())
            .filter(|gm_notes| !gm_notes.trim().is_empty())
            .map(|gm_notes| gm_notes.chars().take(800).collect()),
    })
}

/// The world's meters and every existing place with its exits, for the GM.
pub(crate) fn build_world(defs: &PackDefs, world: &ecs::World<Save>) -> Result<WorldView, Reason> {
    let place_ids = (world.reader().entity_ids().iter()).filter_map(|id| match id {
        entity::Id::Place(place_id) => Some(place_id.as_str()),
        _ => None,
    });
    let places = place_ids.map(|id| {
        Ok(WorldPlaceSummary {
            id: id.to_string(),
            name: text::get_place_name(defs, id).ok_or(Reason::UnknownId)?,
            exits: travel::list_exit_summaries(defs, world, id),
        })
    });
    Ok(WorldView {
        world_meters: list_shown_meters(defs, world, &entity::Id::World),
        places: places.collect::<Result<_, Reason>>()?,
    })
}

/// The name of each of `actor_ids`, in the same order.
fn list_actor_names(defs: &PackDefs, actor_ids: &[ActorId]) -> Result<Vec<String>, Reason> {
    (actor_ids.iter())
        .map(|id| defs.get_name(id.as_str()).map(str::to_string))
        .collect::<Option<_>>()
        .ok_or(Reason::UnknownId)
}

/// Each item of `item_counts`, with its count and name.
fn build_item_stacks<'a>(
    defs: &PackDefs,
    item_counts: impl Iterator<Item = (&'a str, &'a u32)>,
) -> Result<Vec<ItemStack>, Reason> {
    item_counts
        .map(|(id, count)| {
            Ok(ItemStack {
                id: id.to_string(),
                count: *count,
                name: defs.get_name(id).ok_or(Reason::UnknownId)?.to_string(),
            })
        })
        .collect()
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
