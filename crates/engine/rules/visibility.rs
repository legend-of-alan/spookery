//! What one viewer may hear from a round.

use std::collections::BTreeSet;

use spookery_protocol::ChangeView;

use crate::ecs::{self, Component as _};
use crate::entity;
use crate::game::change::{Change, ChangeValue};
use crate::game::component::{Act, ActorLocation, Item, Meter, Modifier, Note, Place, WieldedItem};
use crate::game::entity::globals;
use crate::game::{component, Save};
use crate::pack_defs;
use crate::pack_defs::entity::{ActorId, PlaceId};
use crate::pack_defs::PackDefs;
use crate::rules::effect::{self, Effect};

/// Who is asking.
pub(crate) enum Recipient {
    /// The referee sees every change.
    Gm,
    Actor(ActorId),
}

/// The changes and narrate lines for one seat.
pub(crate) struct Delivery {
    pub changed_keys: Vec<String>,
    /// The changes this seat may know, as its player is sent them.
    pub changes: Vec<ChangeView>,
    pub narrations: Vec<String>,
}

/// One narrate line addressed to one person. Returned from the engine's round to the host
/// table, which sends it to that one player.
pub struct RecipientLine {
    pub to: ActorId,
    pub text: String,
}

/// The change keys one actor can see, and the changes they are shown. Returned
/// from the engine's round to the host table, which sends the changes to that actor's player.
pub struct ViewerChanges {
    pub viewer: ActorId,
    pub changed_keys: Vec<String>,
    pub changes: Vec<ChangeView>,
}

/// Changes and narrate lines this seat can receive.
pub(crate) fn show_to(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    seat: &Recipient,
    changes: &[Change],
    effects: &[Effect],
) -> Delivery {
    let actor_id = match seat {
        Recipient::Gm => None,
        Recipient::Actor(id) => Some(id),
    };
    let visible: Vec<Change> = changes
        .iter()
        .filter(|change| actor_id.is_none_or(|id| can_see(defs, world, id, change)))
        .cloned()
        .collect();
    let mut keys = BTreeSet::new();
    let mut views = Vec::new();
    for change in &visible {
        keys.insert(change.key.to_string());
        if actor_id.is_some() {
            views.extend(to_change_view(defs, change));
        }
    }
    Delivery {
        changed_keys: keys.into_iter().collect(),
        changes: views,
        narrations: list_narrations(effects, actor_id),
    }
}

/// The entry a player is sent for a change they may know, or none while its value has no wire
/// meaning: a modifier's and busy's values are the journal's.
fn to_change_view(defs: &PackDefs, change: &Change) -> Option<ChangeView> {
    let key = &change.key;
    if [Modifier::ID, Act::BUSY].contains(&key.component_id) {
        return None;
    }
    let entity_name = match &key.entity_id {
        entity::Id::Actor(id) => defs.get_name(id.as_str()).map(str::to_string),
        entity::Id::Place(id) => crate::rules::lines::get_place_name(defs, id.as_str()),
        entity::Id::Path(_) => None,
        entity::Id::Story(id) => defs.get_name(id.as_str()).map(str::to_string),
        entity::Id::Global => None,
    };
    let entry_id = key.entry_id.clone().unwrap_or_default();
    let entry_name = match (key.component_id, &change.after) {
        (Place::ID, Some(ChangeValue::Text(after_id))) => {
            let before_id = change.before.as_ref().and_then(ChangeValue::as_text);
            find_place_change_name(defs, before_id, after_id)
        }
        (Item::ID, _) => defs.get_name(&entry_id).map(str::to_string),
        (Meter::ID, _) => {
            (defs.get_meter_def(key.entity_id.as_ref(), &entry_id)).map(|def| def.name.clone())
        }
        _ => None,
    };
    Some(ChangeView {
        component_id: key.component_id.to_string(),
        entity_id: key.entity_id.to_string(),
        entity_name: entity_name.unwrap_or_default(),
        entry_name: entry_name.unwrap_or_default(),
        entry_id,
        before: change.before.clone(),
        after: change.after.clone(),
    })
}

/// The name a player reads for a `place` change's `after_id`: the place's name, or for
/// `path:<id>` the name of the exit that path leaves `before_id` by.
fn find_place_change_name(
    defs: &PackDefs,
    before_id: Option<&str>,
    after_id: &str,
) -> Option<String> {
    if let Some(name) = crate::rules::lines::get_place_name(defs, after_id) {
        return Some(name);
    }
    let Ok(pack_defs::grammar::Object::Path(path_id)) = pack_defs::grammar::Object::parse(after_id)
    else {
        return None;
    };
    let exit = defs.paths.get(&path_id)?.get_exit_from(before_id?)?;
    Some(exit.get_name(defs).to_string())
}

fn list_narrations(effects: &[Effect], viewer_id: Option<&ActorId>) -> Vec<String> {
    let mut lines = Vec::new();
    for effect in effects {
        let effect::Kind::Narrate { to_ids, text } = &effect.kind else {
            continue;
        };
        if viewer_id.is_none_or(|id| to_ids.contains(id)) {
            lines.push(text.clone());
        }
    }
    lines
}

fn can_see(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    viewer_id: &ActorId,
    change: &Change,
) -> bool {
    if !world.actors().contains(viewer_id) {
        return false;
    }
    let key = &change.key;
    let entry_id = key.entry_id.as_deref().unwrap_or_default();
    match (key.component_id, &key.entity_id) {
        (Meter::ID, entity::Id::Global | entity::Id::Story(_)) => {
            is_shown(defs, &key.entity_id, entry_id)
        }
        (Meter::ID, entity::Id::Place(place)) => {
            read_place_id(world, viewer_id) == Some(place.as_str())
                && is_shown(defs, &key.entity_id, entry_id)
        }
        (Meter::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id && is_shown(defs, &key.entity_id, entry_id)
        }
        (Modifier::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id && defs.modifiers.get(entry_id).is_some_and(|def| !def.hidden)
        }
        (Item::ID, entity::Id::Place(place)) => {
            read_place_id(world, viewer_id) == Some(place.as_str())
        }
        (Note::ID, entity::Id::Global) => can_see_note(world, viewer_id, entry_id),
        (Place::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id
                || shares_place(world, viewer_id, actor_id)
                || is_at(world, viewer_id, change.before.as_ref())
                || is_at(world, viewer_id, change.after.as_ref())
        }
        (Act::BUSY | Item::ID | WieldedItem::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id || shares_place(world, viewer_id, actor_id)
        }
        _ => false,
    }
}

/// Whether the pack shows meter `meter_id` on `entity_id` to players.
fn is_shown(defs: &PackDefs, entity_id: &entity::Id, meter_id: &str) -> bool {
    defs.get_meter_def(entity_id.as_ref(), meter_id)
        .is_some_and(|def| !def.hidden)
}

/// The place `viewer_id` stands in, `None` while they walk. The place is borrowed for as long as
/// both the save and the id are.
fn read_place_id<'w>(world: &'w ecs::World<Save>, viewer_id: &'w ActorId) -> Option<&'w str> {
    let place = world.actors().get::<component::Place>(viewer_id).place_id();
    place.map(PlaceId::as_str)
}

/// Where `actor_id` stands. The position is borrowed for as long as both the save and the id
/// are.
fn read_position<'w>(
    world: &'w ecs::World<Save>,
    actor_id: &'w ActorId,
) -> Option<&'w ActorLocation> {
    world.actors().get::<component::Place>(actor_id).get()
}

/// The viewer stands where `actor_id` does: in one place, or on one path either way.
fn shares_place(world: &ecs::World<Save>, viewer_id: &ActorId, actor_id: &ActorId) -> bool {
    match (
        read_position(world, viewer_id),
        read_position(world, actor_id),
    ) {
        (Some(viewer), Some(actor)) => viewer.is_with(actor),
        _ => false,
    }
}

fn is_at(world: &ecs::World<Save>, viewer_id: &ActorId, change_side: Option<&ChangeValue>) -> bool {
    match (read_position(world, viewer_id), change_side) {
        (Some(position), Some(ChangeValue::Text(position_text))) => position.is_at(position_text),
        _ => false,
    }
}

fn can_see_note(world: &ecs::World<Save>, viewer_id: &ActorId, id: &str) -> bool {
    let note = world.globals().get::<Note>(&globals::Id).get(id);
    note.is_some_and(|note| note.is_read_by(viewer_id, read_place_id(world, viewer_id)))
}
