//! One effect: its kind, and the fields that kind carries.

use std::fmt;

use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::ecs;
use crate::entity;
use crate::game::component::{ActorLocation, Note};
use crate::game::entity::globals;
use crate::game::{change, component, MemoryLine, Presence, Save};
use crate::intent::Intent;
use crate::pack_defs::entity::{ActorId, PlaceId};
use crate::pack_defs::PackDefs;
use crate::rules::{meter, modifier};
use crate::Reason;

/// One effect. JSON is `kind`, `as`, `intent`, then the fields of `kind`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub kind: Kind,
    /// The actor the effect was written as, or `None` for a change rule on a world change.
    pub actor_id: Option<ActorId>,
    pub intent_id: String,
}

/// JSON with key order `kind`, `as`, `intent`, then payload fields.
impl fmt::Display for Effect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&serde_json::to_string(self).expect("effect json"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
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
        #[serde(rename = "actor", default, skip_serializing_if = "Option::is_none")]
        actor_id: Option<ActorId>,
        #[serde(rename = "place", default, skip_serializing_if = "Option::is_none")]
        place_id: Option<PlaceId>,
        id: String,
        delta: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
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
    Wield {
        #[serde(rename = "actor")]
        actor_id: ActorId,
        id: String,
    },
    Unwield {
        #[serde(rename = "actor")]
        actor_id: ActorId,
    },
    Move {
        #[serde(rename = "actor")]
        actor_id: ActorId,
        from: ActorLocation,
        to: ActorLocation,
        /// Exact tick of a timed arrival. Instant moves leave this empty.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arrived_at: Option<u64>,
    },
    Memory {
        #[serde(rename = "actor")]
        actor_id: ActorId,
        tags: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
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
        #[serde(rename = "place", default, skip_serializing_if = "Option::is_none")]
        place_id: Option<PlaceId>,
        text: String,
    },
    Narrate {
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

/// Reads what `serialize` writes. A `kind` the engine does not run is `UNKNOWN_EFFECT`.
impl<'de> Deserialize<'de> for Effect {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut fields = Map::deserialize(deserializer)?;
        let actor_id = fields
            .shift_remove("as")
            .map(ActorId::deserialize)
            .transpose()
            .map_err(D::Error::custom)?;
        let intent_id = fields
            .shift_remove("intent")
            .ok_or_else(|| D::Error::missing_field("intent"))?;
        let intent_id = String::deserialize(intent_id).map_err(D::Error::custom)?;
        let variant = fields
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let kind = Kind::deserialize(Value::Object(fields)).map_err(|err| {
            let unknown = variant.is_some_and(|variant| {
                err.to_string()
                    .starts_with(&format!("unknown variant `{variant}`"))
            });
            if unknown {
                D::Error::custom(Reason::UnknownEffect)
            } else {
                D::Error::custom(err)
            }
        })?;
        if let Kind::Item {
            actor_id, place_id, ..
        } = &kind
        {
            if actor_id.is_some() == place_id.is_some() {
                return Err(D::Error::custom(Reason::Schema));
            }
        }
        Ok(Effect {
            kind,
            actor_id,
            intent_id,
        })
    }
}

impl Effect {
    pub(crate) fn new(actor_id: Option<&ActorId>, intent_id: &str, kind: Kind) -> Self {
        Effect {
            kind,
            actor_id: actor_id.cloned(),
            intent_id: intent_id.to_string(),
        }
    }

    /// Write this effect into `world`, which has a round open on it, with `presence` seated.
    pub(crate) fn apply(
        self,
        defs: &PackDefs,
        world: &mut ecs::World<Save>,
        presence: &Presence,
        intent: &Intent,
    ) -> Result<(), Reason> {
        if !matches_viewer(intent, &self) {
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
                actor_id,
                place_id,
                id,
                delta,
                max,
            } => match (actor_id, place_id) {
                (Some(actor_id), None) => {
                    (world.actors_mut().get_mut::<component::Item>(&actor_id))
                        .shift(&id, delta, max)
                }
                (None, Some(place_id)) => {
                    if !defs.places.contains_key(&place_id) {
                        return Err(Reason::UnknownId);
                    }
                    (world.places_mut().get_mut::<component::Item>(&place_id))
                        .shift(&id, delta, max)
                }
                _ => Err(Reason::Schema),
            },
            Kind::Modifier {
                actor_id,
                id,
                add,
                ticks,
            } => modifier::apply(defs, world, &actor_id, &id, add, ticks),
            Kind::Wield { actor_id, id } => {
                let item = defs.items.get(&id).ok_or(Reason::UnknownId)?;
                if !item.tags.iter().any(|tag| tag == "weapon") {
                    return Err(Reason::NotAWeapon);
                }
                let mut actors = world.actors_mut();
                (actors.get_mut::<component::WieldedItem>(&actor_id)).set(Some(&id))
            }
            Kind::Unwield { actor_id } => {
                let mut actors = world.actors_mut();
                (actors.get_mut::<component::WieldedItem>(&actor_id)).set(None)
            }
            Kind::Move {
                actor_id, from, to, ..
            } => move_to(defs, world, presence, intent, &actor_id, &from, &to),
            Kind::Memory {
                actor_id,
                tags,
                text,
            } => remember(defs, world, intent, &actor_id, tags, text),
            Kind::Flag {
                entity_id,
                flag_id,
                value,
            } => {
                let can_hold_flag = match &entity_id {
                    entity::Id::Place(id) => defs.places.contains_key(id),
                    entity::Id::Path(id) => {
                        (defs.paths.get(id)).is_some_and(|path_def| path_def.has_flag(&flag_id))
                    }
                    entity::Id::Story(id) => defs.stories.contains_key(id),
                    entity::Id::Actor(_) | entity::Id::Global => true,
                };
                if flag_id.is_empty() || !can_hold_flag {
                    return Err(Reason::UnknownId);
                }
                match &entity_id {
                    entity::Id::Actor(id) => {
                        (world.actors_mut().get_mut::<component::Flag>(id)).set(&flag_id, value)
                    }
                    entity::Id::Place(id) => {
                        (world.places_mut().get_mut::<component::Flag>(id)).set(&flag_id, value)
                    }
                    entity::Id::Path(id) => {
                        (world.paths_mut().get_mut::<component::Flag>(id)).set(&flag_id, value)
                    }
                    entity::Id::Story(id) => {
                        (world.stories_mut().get_mut::<component::Flag>(id)).set(&flag_id, value)
                    }
                    entity::Id::Global => {
                        let mut globals = world.globals_mut();
                        (globals.get_mut::<component::Flag>(&globals::Id)).set(&flag_id, value)
                    }
                }
            }
            Kind::Note {
                note_id,
                to_ids,
                place_id,
                text,
            } => {
                if place_id
                    .as_ref()
                    .is_some_and(|place_id| !defs.places.contains_key(place_id))
                {
                    return Err(Reason::UnknownId);
                }
                let note = Note {
                    to_ids: to_ids.into_iter().collect(),
                    place_id,
                    text,
                };
                let mut globals = world.globals_mut();
                globals.get_mut::<Note>(&globals::Id).leave(&note_id, note)
            }
            Kind::Narrate { .. } => Ok(()),
        }
    }
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Meter { .. } => "meter",
            Kind::Item { .. } => "item",
            Kind::Modifier { .. } => "modifier",
            Kind::Wield { .. } => "wield",
            Kind::Unwield { .. } => "unwield",
            Kind::Move { .. } => "move",
            Kind::Memory { .. } => "memory",
            Kind::Flag { .. } => "flag",
            Kind::Note { .. } => "note",
            Kind::Narrate { .. } => "narrate",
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

fn matches_viewer(intent: &Intent, effect: &Effect) -> bool {
    effect.actor_id == intent.actor_id
}

/// Move the intent's own actor from `from` to `to`, a place or the exit they walk. A PC moves
/// only while a player is seated.
fn move_to(
    defs: &PackDefs,
    world: &mut ecs::World<Save>,
    presence: &Presence,
    intent: &Intent,
    actor_id: &ActorId,
    from: &ActorLocation,
    to: &ActorLocation,
) -> Result<(), Reason> {
    if intent.actor_id.as_ref() != Some(actor_id) {
        return Err(Reason::ActorMismatch);
    }
    let actors = world.actors();
    if presence.players == 0 && actors.get::<component::ControlType>(actor_id).is_pc() {
        return Err(Reason::SessionEmpty);
    }
    let place = actors.get::<component::Place>(actor_id).get();
    if place.ok_or(Reason::UnknownId)? != from {
        return Err(Reason::OutOfRange);
    }
    if !to.is_known(defs) {
        return Err(Reason::NoExit);
    }
    (world.actors_mut().get_mut::<component::Place>(actor_id)).set(to.clone())
}

fn remember(
    defs: &PackDefs,
    world: &mut ecs::World<Save>,
    intent: &Intent,
    actor_id: &ActorId,
    mut tags: Vec<String>,
    text: Option<String>,
) -> Result<(), Reason> {
    if intent.actor_id.as_ref() != Some(actor_id) {
        return Err(Reason::ActorMismatch);
    }
    if text.as_ref().is_some_and(|text| text.chars().count() > 240) {
        return Err(Reason::Schema);
    }
    if world.list_memories().count() as u64 >= defs.budget.max_memory_writes {
        return Err(Reason::Budget);
    }
    ecs::sort_unique(&mut tags);
    let line = MemoryLine {
        round_index: world.round_index,
        actor_id: actor_id.clone(),
        intent_id: intent.id.clone(),
        tags,
        text,
    };
    Ok(world.report(change::Report::Memory(line))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::{Source, Target};
    use crate::testing;

    #[test]
    fn a_flag_goes_only_on_a_place_path_or_story_the_pack_defines() {
        let (defs, save) = testing::load_docks();
        let world = &mut ecs::World::new(save);
        world.open_round(defs.budget.max_state_keys_mutated);
        let before = serde_json::to_string(&**world).unwrap();
        let intent = Intent::new(String::new(), 1, None, Source::Engine, "", Target::Empty);
        for (entity_id, flag_id) in [
            (entity::Id::Place("nowhere".into()), "lit"),
            (entity::Id::Path("nowhere".into()), "open"),
            (entity::Id::Story("nowhere".into()), "lit"),
        ] {
            let flag = Kind::Flag {
                entity_id,
                flag_id: flag_id.to_string(),
                value: true,
            };
            let effect = Effect::new(None, "", flag);
            let message = format!("the pack does not define the entity of {effect}");
            let applied = effect.apply(&defs, world, &Presence::default(), &intent);
            assert_eq!(applied, Err(Reason::UnknownId), "{message}");
        }
        let after = serde_json::to_string(&**world).unwrap();
        assert_eq!(after, before, "the save is unchanged");
    }
}
