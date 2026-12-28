//! What one viewer may see from a round.

use std::collections::BTreeSet;

use spookery_protocol::ChangeView;

use crate::game::change::Change;
use crate::game::ecs::{self, Component as _};
use crate::game::entity::component::{Act, Area, Equipment, Item, Meter, Modifier, Note};
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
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

/// The changes and shown texts for one recipient.
pub(crate) struct Notification {
    pub changed_keys: Vec<String>,
    /// The changes this recipient may know, as its player is sent them.
    pub changes: Vec<ChangeView>,
    pub texts: Vec<String>,
}

/// One shown text addressed to one actor. Returned from the engine's round to the host,
/// which sends it to that one player.
pub struct RecipientText {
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

/// Changes and shown texts this recipient can receive.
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
        texts: list_texts(effects, actor_id),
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
        entity::Id::Area(id) => text::get_area_name(defs, id.as_str()),
        entity::Id::Story(id) => defs.get_name(id.as_str()).map(str::to_string),
        entity::Id::World => None,
    };
    let entry_id = key.entry_id.clone().unwrap_or_default();
    let entry_name = match (key.component_id, &change.after) {
        (Area::ID, Some(ChangeValue::Text(area_id))) => text::get_area_name(defs, area_id),
        (Item::ID, _) => defs.get_name(&entry_id).map(str::to_string),
        (Meter::ID, _) => {
            (defs.get_meter_def(&key.entity_id, &entry_id)).map(|def| def.name.clone())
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

fn list_texts(effects: &[Effect], viewer_id: Option<&ActorId>) -> Vec<String> {
    let mut texts = Vec::new();
    for effect in effects {
        let effect::Kind::Show { to_ids, text } = &effect.kind else {
            continue;
        };
        if viewer_id.is_none_or(|id| to_ids.contains(id)) {
            texts.push(text.clone());
        }
    }
    texts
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
        (Meter::ID, entity::Id::Area(area_id)) => {
            read_area_id(world, viewer_id) == Some(area_id.as_str())
                && is_shown(defs, &key.entity_id, entry_id)
        }
        (Meter::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id && is_shown(defs, &key.entity_id, entry_id)
        }
        (Modifier::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id && defs.modifiers.get(entry_id).is_some_and(|def| !def.hidden)
        }
        (Note::ID, entity::Id::World) => can_see_note(world, viewer_id, entry_id),
        (Area::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id
                || shares_area(world, viewer_id, actor_id)
                || is_in(world, viewer_id, change.before.as_ref())
                || is_in(world, viewer_id, change.after.as_ref())
        }
        (Act::BUSY | Item::ID | Equipment::ID, entity::Id::Actor(actor_id)) => {
            viewer_id == actor_id || shares_area(world, viewer_id, actor_id)
        }
        _ => false,
    }
}

/// Whether the pack shows meter `meter_id` on `entity_id` to players.
fn is_shown(defs: &PackDefs, entity_id: &entity::Id, meter_id: &str) -> bool {
    defs.get_meter_def(entity_id, meter_id)
        .is_some_and(|def| !def.hidden)
}

/// The area `actor_id` is in.
fn read_area_id<'w>(world: &'w ecs::World<Save>, actor_id: &ActorId) -> Option<&'w str> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    let area_id = world.reader().get::<Area>(&entity_id).get();
    area_id.map(AreaId::as_str)
}

fn shares_area(world: &ecs::World<Save>, viewer_id: &ActorId, actor_id: &ActorId) -> bool {
    let viewer_area_id = read_area_id(world, viewer_id);
    viewer_area_id.is_some() && viewer_area_id == read_area_id(world, actor_id)
}

fn is_in(world: &ecs::World<Save>, viewer_id: &ActorId, change_side: Option<&ChangeValue>) -> bool {
    let area_id = change_side.and_then(ChangeValue::as_text);
    area_id.is_some() && read_area_id(world, viewer_id) == area_id
}

fn can_see_note(world: &ecs::World<Save>, viewer_id: &ActorId, id: &str) -> bool {
    let note = world.reader().get::<Note>(&entity::Id::World).get(id);
    note.is_some_and(|note| note.is_read_by(viewer_id, read_area_id(world, viewer_id)))
}
