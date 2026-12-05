//! What one viewer may hear from a round.

use std::collections::BTreeSet;

use spookery_protocol::ChangeView;

use crate::game::change::Change;
use crate::game::ecs::{self, Component as _};
use crate::game::entity::component::{Act, Item, Meter, Modifier, Note, Position, WieldedItemId};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId, PlaceId};
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::rules::effect::{self, Effect};
use crate::rules::view::text;
use spookery_protocol::ChangeValue;

/// Who is asking.
pub(crate) enum Recipient {
    /// The referee sees every change.
    Gm,
    Actor(ActorId),
}

/// The changes and narrate lines for one recipient.
pub(crate) struct Notification {
    pub changed_keys: Vec<String>,
    /// The changes this recipient may know, as its player is sent them.
    pub changes: Vec<ChangeView>,
    pub narrations: Vec<String>,
}

/// One narrate line addressed to one person. Returned from the engine's round to the host,
/// which sends it to that one player.
pub struct RecipientLine {
    pub actor_id: ActorId,
    pub text: String,
}

/// The change keys one actor can see, and the changes they are shown. Returned
/// from the engine's round to the host, which sends the changes to that actor's player.
pub struct ViewerChanges {
    pub viewer_id: ActorId,
    pub changed_keys: Vec<String>,
    pub changes: Vec<ChangeView>,
}

/// Changes and narrate lines this recipient can receive.
pub(crate) fn show_to(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    recipient: &Recipient,
    changes: &[Change],
    effects: &[Effect],
) -> Notification {
    let actor_id = match recipient {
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
    Notification {
        changed_keys: keys.into_iter().collect(),
        changes: views,
        narrations: list_narrations(effects, actor_id),
    }
}

/// The entry a player is sent for a change they may know, or none while its value has no wire
/// meaning: a modifier's and busy's values are the journal's. The protocol calls a
/// position `place`.
fn to_change_view(defs: &PackDefs, change: &Change) -> Option<ChangeView> {
    let key = &change.key;
    if [Modifier::ID, Act::BUSY].contains(&key.component_id) {
        return None;
    }
    let entity_name = match &key.entity_id {
        entity::Id::Actor(id) => defs.get_name(id.as_str()).map(str::to_string),
        entity::Id::Place(id) => text::get_place_name(defs, id.as_str()),
        entity::Id::Path(_) => None,
        entity::Id::Story(id) => defs.get_name(id.as_str()).map(str::to_string),
        entity::Id::World => None,
    };
    let entry_id = key.entry_id.clone().unwrap_or_default();
    let entry_name = match (key.component_id, &change.after) {
        (Position::ID, Some(ChangeValue::Text(after_position_text))) => {
            let before_position_text = change.before.as_ref().and_then(ChangeValue::as_text);
            find_position_change_name(defs, before_position_text, after_position_text)
        }
        (Item::ID, _) => defs.get_name(&entry_id).map(str::to_string),
        (Meter::ID, _) => {
            (defs.get_meter_def(&key.entity_id, &entry_id)).map(|def| def.name.clone())
        }
        _ => None,
    };
    Some(ChangeView {
        component_id: match key.component_id {
            Position::ID => "place".to_string(),
            component_id => component_id.to_string(),
        },
        entity_id: key.entity_id.to_string(),
        entity_name: entity_name.unwrap_or_default(),
        entry_name: entry_name.unwrap_or_default(),
        entry_id,
        before: change.before.clone(),
        after: change.after.clone(),
    })
}

/// The name a player reads for a `position` change's `after_position_text`: the place's name, or for
/// `path:<id>` the name of the exit that path leaves `before_position_text` by.
fn find_position_change_name(
    defs: &PackDefs,
    before_position_text: Option<&str>,
    after_position_text: &str,
) -> Option<String> {
    if let Some(name) = text::get_place_name(defs, after_position_text) {
        return Some(name);
    }
    let Ok(pack_defs::grammar::Object::Path(path_id)) =
        pack_defs::grammar::Object::parse(after_position_text)
    else {
        return None;
    };
    let exit = defs
        .paths
        .get(&path_id)?
        .get_exit_from(before_position_text?)?;
    Some(exit.get_name(defs).to_string())
}

fn list_narrations(effects: &[Effect], viewer_id: Option<&ActorId>) -> Vec<String> {
    let mut narrations = Vec::new();
    for effect in effects {
        let effect::Kind::Narrate {
            to_ids,
            text: narration,
        } = &effect.kind
        else {
            continue;
        };
        if viewer_id.is_none_or(|id| to_ids.contains(id)) {
            narrations.push(narration.clone());
        }
    }
    narrations
}

fn can_see(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    viewer_id: &ActorId,
    change: &Change,
) -> bool {
    if !world
        .reader()
        .contains(&entity::Id::Actor(viewer_id.clone()))
    {
        return false;
    }
    let key = &change.key;
    let entry_id = key.entry_id.as_deref().unwrap_or_default();
    match (key.component_id, &key.entity_id) {
        (Meter::ID, entity::Id::World | entity::Id::Story(_)) => {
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
        (Note::ID, entity::Id::World) => can_see_note(world, viewer_id, entry_id),
        (Position::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id
                || shares_place(world, viewer_id, actor_id)
                || is_at(world, viewer_id, change.before.as_ref())
                || is_at(world, viewer_id, change.after.as_ref())
        }
        (Act::BUSY | Item::ID | WieldedItemId::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id || shares_place(world, viewer_id, actor_id)
        }
        _ => false,
    }
}

/// Whether the pack shows meter `meter_id` on `entity_id` to players.
fn is_shown(defs: &PackDefs, entity_id: &entity::Id, meter_id: &str) -> bool {
    defs.get_meter_def(entity_id, meter_id)
        .is_some_and(|def| !def.hidden)
}

/// The place `viewer_id` stands in, `None` while they walk.
fn read_place_id<'w>(world: &'w ecs::World<Save>, viewer_id: &ActorId) -> Option<&'w str> {
    let position = read_position(world, viewer_id);
    position.and_then(Position::place_id).map(PlaceId::as_str)
}

/// Where `actor_id` stands.
fn read_position<'w>(world: &'w ecs::World<Save>, actor_id: &ActorId) -> Option<&'w Position> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    world.reader().get::<Position>(&entity_id).get()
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
    let note = world.reader().get::<Note>(&entity::Id::World).get(id);
    note.is_some_and(|note| note.is_read_by(viewer_id, read_place_id(world, viewer_id)))
}
