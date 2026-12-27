//! One effect: its kind, and the fields that kind carries.

use std::fmt;

use serde::ser::Error as _;
use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::game::ecs;
use crate::game::entity::component::{self, Note, Transform};
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::item::EquipmentSlot;
use crate::game::pack_defs::PackDefs;
use crate::game::{change, Presence, Save};
use crate::intent::Intent;
use crate::rules::{meter, modifier};
use crate::Reason;

/// One effect. JSON is `kind`, `as`, `intent`, then the fields of `kind`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub kind: Kind,
    /// The actor the effect was written as, or `None` for a change rule on a world change.
    pub actor_id: Option<ActorId>,
    pub intent_id: String,
    /// The rule that made the effect, or `None` for one the engine made. It is not in the JSON.
    pub rule_id: Option<String>,
}

/// JSON with key order `kind`, `as`, `intent`, then payload fields.
impl fmt::Display for Effect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&serde_json::to_string(self).expect("effect json"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    Meter {
        #[serde(rename = "entity")]
        entity_id: entity::Id,
        #[serde(rename = "key")]
        meter_id: String,
        #[serde(flatten)]
        write: component::meter::Write,
    },
    Item {
        #[serde(rename = "entity")]
        entity_id: entity::Id,
        /// The tile the item lies on, when `entity_id` is an area.
        #[serde(rename = "tile", skip_serializing_if = "Option::is_none")]
        position: Option<Position>,
        id: String,
        delta: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        max: Option<i64>,
    },
    /// One application of modifier `id`, of magnitude `add`, to an actor, lasting `ticks`.
    Modifier {
        #[serde(rename = "actor")]
        actor_id: ActorId,
        id: String,
        add: i64,
        ticks: u64,
    },
    Equip {
        #[serde(rename = "actor")]
        actor_id: ActorId,
        id: String,
    },
    Unequip {
        #[serde(rename = "actor")]
        actor_id: ActorId,
        id: String,
    },
    Move {
        #[serde(rename = "actor")]
        actor_id: ActorId,
        #[serde(rename = "from_area")]
        from_area_id: AreaId,
        #[serde(rename = "from")]
        from_transform: Transform,
        #[serde(rename = "to_area")]
        to_area_id: AreaId,
        #[serde(rename = "to")]
        to_transform: Transform,
        /// Exact tick of a timed arrival. Instant moves leave this empty.
        #[serde(skip_serializing_if = "Option::is_none")]
        arrived_at: Option<u64>,
    },
    Memory {
        #[serde(rename = "actor")]
        actor_id: ActorId,
        tags: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    Flag {
        #[serde(rename = "entity")]
        entity_id: entity::Id,
        #[serde(rename = "key")]
        flag_id: String,
        value: bool,
    },
    Note {
        #[serde(rename = "id")]
        note_id: String,
        #[serde(rename = "to")]
        to_ids: Vec<ActorId>,
        #[serde(rename = "area", skip_serializing_if = "Option::is_none")]
        area_id: Option<AreaId>,
        text: String,
    },
    Show {
        #[serde(rename = "to")]
        to_ids: Vec<ActorId>,
        text: String,
    },
}

/// Writes `kind`, then `as` when there is one, then `intent`, then the fields of `kind`.
impl Serialize for Effect {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Value::Object(mut fields) =
            serde_json::to_value(&self.kind).map_err(S::Error::custom)?
        else {
            return Err(S::Error::custom("effect kind is not an object"));
        };
        fields.shift_insert(1, "intent".into(), self.intent_id.clone().into());
        if let Some(actor_id) = &self.actor_id {
            fields.shift_insert(1, "as".into(), actor_id.to_string().into());
        }
        fields.serialize(serializer)
    }
}

impl Effect {
    pub(crate) fn new(actor_id: Option<&ActorId>, intent_id: &str, kind: Kind) -> Self {
        Effect {
            kind,
            actor_id: actor_id.cloned(),
            intent_id: intent_id.to_string(),
            rule_id: None,
        }
    }

    /// Write this effect into `world`, which has a round open on it, with `presence` in the session.
    pub(crate) fn apply(
        self,
        defs: &PackDefs,
        world: &mut ecs::Writer<'_, Save>,
        presence: &Presence,
        intent: &Intent,
    ) -> Result<(), Reason> {
        if !is_intent_actor(intent, &self) {
            return Err(Reason::ViewerMismatch);
        }
        match self.kind {
            Kind::Meter {
                entity_id,
                meter_id,
                write,
            } => {
                let component::meter::Write::Offset(delta) = write;
                meter::shift(defs, world, &entity_id, &meter_id, delta)
            }
            Kind::Item {
                entity_id,
                position,
                id,
                delta,
                max,
            } => match position {
                Some(position) => (world.get_mut::<component::FloorItem>(&entity_id))
                    .shift(position, &id, delta, max),
                None => (world.get_mut::<component::Item>(&entity_id)).shift(&id, delta, max),
            },
            Kind::Modifier {
                actor_id,
                id,
                add,
                ticks,
            } => modifier::apply(defs, world, &actor_id, &id, add, ticks),
            Kind::Equip { actor_id, id } => {
                let slot = get_equipment_slot(defs, &id)?;
                let entity_id = entity::Id::Actor(actor_id);
                (world.get_mut::<component::Equipment>(&entity_id)).set(slot, Some(&id))
            }
            Kind::Unequip { actor_id, id } => {
                let slot = get_equipment_slot(defs, &id)?;
                let entity_id = entity::Id::Actor(actor_id);
                let equipment = world.reader().get::<component::Equipment>(&entity_id);
                if equipment.get(slot.as_str()) != Some(&id) {
                    return Ok(());
                }
                (world.get_mut::<component::Equipment>(&entity_id)).set(slot, None)
            }
            Kind::Move {
                actor_id,
                from_area_id,
                from_transform,
                to_area_id,
                to_transform,
                ..
            } => {
                let (from, to) = ((from_area_id, from_transform), (to_area_id, to_transform));
                move_to(world, presence, intent, &actor_id, from, to)
            }
            Kind::Memory {
                actor_id,
                tags,
                text,
            } => remember(world, intent, &actor_id, tags, text),
            Kind::Flag {
                entity_id,
                flag_id,
                value,
            } => {
                if flag_id.is_empty() {
                    return Err(Reason::UnknownId);
                }
                (world.get_mut::<component::Flag>(&entity_id)).set(&flag_id, value)
            }
            Kind::Note {
                note_id,
                to_ids,
                area_id,
                text,
            } => {
                let area_entity_id = area_id.clone().map(entity::Id::Area);
                if area_entity_id.is_some_and(|id| !world.reader().contains(&id)) {
                    return Err(Reason::UnknownId);
                }
                let note = Note {
                    to_ids: to_ids.into_iter().collect(),
                    area_id,
                    text,
                };
                (world.get_mut::<Note>(&entity::Id::World)).leave(&note_id, note)
            }
            Kind::Show { .. } => Ok(()),
        }
    }
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Meter { .. } => "meter",
            Kind::Item { .. } => "item",
            Kind::Modifier { .. } => "modifier",
            Kind::Equip { .. } => "equip",
            Kind::Unequip { .. } => "unequip",
            Kind::Move { .. } => "move",
            Kind::Memory { .. } => "memory",
            Kind::Flag { .. } => "flag",
            Kind::Note { .. } => "note",
            Kind::Show { .. } => "show",
        }
    }
}

/// The effect's fields minus `kind`, keys in declaration order.
pub(crate) fn to_json(effect: &Effect) -> String {
    let Ok(Value::Object(mut fields)) = serde_json::to_value(&effect.kind) else {
        unreachable!("effect kinds are objects")
    };
    fields.shift_remove("kind");
    serde_json::to_string(&fields).expect("effect payload")
}

fn is_intent_actor(intent: &Intent, effect: &Effect) -> bool {
    effect.actor_id == intent.actor_id
}

/// The slot `item_id` is equipped in. An item with none is `NOT_EQUIPMENT`.
fn get_equipment_slot(defs: &PackDefs, item_id: &str) -> Result<EquipmentSlot, Reason> {
    let item = defs.items.get(item_id).ok_or(Reason::UnknownId)?;
    item.equipment_slot.ok_or(Reason::NotEquipment)
}

/// Move the intent's own actor from `from` to `to`, each an area and a transform in it. A PC moves
/// only while a player is in the session.
fn move_to(
    world: &mut ecs::Writer<'_, Save>,
    presence: &Presence,
    intent: &Intent,
    actor_id: &ActorId,
    from: (AreaId, Transform),
    (to_area_id, to): (AreaId, Transform),
) -> Result<(), Reason> {
    if intent.actor_id.as_ref() != Some(actor_id) {
        return Err(Reason::ActorMismatch);
    }
    let entity_id = entity::Id::Actor(actor_id.clone());
    let reader = world.reader();
    if presence.players == 0 && reader.get::<component::ControlType>(&entity_id).is_pc() {
        return Err(Reason::SessionEmpty);
    }
    let area_id = reader.get::<component::Area>(&entity_id).get();
    let transform = reader.get::<Transform>(&entity_id).get();
    if area_id.cloned().zip(transform).ok_or(Reason::UnknownId)? != from {
        return Err(Reason::OutOfRange);
    }
    if !reader.contains(&entity::Id::Area(to_area_id.clone())) {
        return Err(Reason::NoExit);
    }
    (world.get_mut::<component::Area>(&entity_id)).set(to_area_id)?;
    (world.get_mut::<Transform>(&entity_id)).set(to)
}

fn remember(
    world: &mut ecs::Writer<'_, Save>,
    intent: &Intent,
    actor_id: &ActorId,
    mut tags: Vec<String>,
    text: Option<String>,
) -> Result<(), Reason> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    if !world.reader().contains(&entity_id) {
        return Err(Reason::UnknownId);
    }
    if text.as_ref().is_some_and(|text| text.chars().count() > 240) {
        return Err(Reason::Schema);
    }
    tags.sort();
    tags.dedup();
    let line = change::MemoryLine {
        round_index: world.round_index,
        actor_id: actor_id.clone(),
        intent_id: intent.id.clone(),
        tags,
        text,
    };
    world.report(change::Report::Memory(line));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::{Source, Target};
    use crate::testing;

    #[test]
    fn a_flag_goes_only_on_an_area_or_story_that_exists() {
        let (defs, save) = testing::load_docks();
        let world = &mut ecs::World::new(save);
        let world = &mut world.writer();
        world.open_round();
        let before = serde_json::to_string::<Save>(world).unwrap();
        let intent = Intent::new(String::new(), 1, None, Source::Engine, "", Target::Empty);
        for (entity_id, flag_id) in [
            (entity::Id::Area("nowhere".into()), "lit"),
            (entity::Id::Story("nowhere".into()), "lit"),
        ] {
            let flag = Kind::Flag {
                entity_id,
                flag_id: flag_id.to_string(),
                value: true,
            };
            let effect = Effect::new(None, "", flag);
            let message = format!("the entity of {effect} does not exist");
            let applied = effect.apply(&defs, world, &Presence::default(), &intent);
            assert_eq!(applied, Err(Reason::UnknownId), "{message}");
        }
        let after = serde_json::to_string::<Save>(world).unwrap();
        assert_eq!(after, before, "the save is unchanged");
    }
}
