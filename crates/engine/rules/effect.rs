//! One effect: its kind, and the fields that kind carries.

use std::fmt;

use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::ecs::component::meter;
use crate::ecs::component::modifier::{self, Modifier};
use crate::ecs::component::ActorLocation;
use crate::ecs::component::Note;
use crate::ecs::entity::globals;
use crate::ecs::{self, component, MemoryLine, Presence};
use crate::entity;
use crate::intent::Intent;
use crate::pack_defs::entity::{ActorId, PlaceId};
use crate::pack_defs::PackDefs;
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
        key: String,
        #[serde(flatten)]
        write: meter::Write,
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
        key: String,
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
        world: &mut ecs::World,
        presence: &Presence,
        intent: &Intent,
    ) -> Result<(), Reason> {
        if !matches_viewer(intent, &self) {
            return Err(Reason::ViewerMismatch);
        }
        match self.kind {
            Kind::Meter {
                entity_id,
                key,
                write,
            } => {
                let meter::Write::Offset(delta) = write;
                (world.entities_mut().get_mut::<component::Meter>(&entity_id)).shift(&key, delta)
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
            } => stack_modifier(defs, world, &actor_id, &id, add, ticks),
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
            } => remember(world, intent, &actor_id, tags, text),
            Kind::Flag {
                entity_id,
                key,
                value,
            } => {
                let path_def = match &entity_id {
                    entity::Id::Path(id) => defs.paths.get(id),
                    _ => None,
                };
                if key.is_empty() || path_def.is_some_and(|path_def| !path_def.has_flag(&key)) {
                    return Err(Reason::UnknownId);
                }
                (world.entities_mut().get_mut::<component::Flag>(&entity_id)).set(&key, value)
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

/// Apply one stack of modifier `id` to an actor that carries its meter, lasting `ticks`, as
/// `modifier::stack` says.
fn stack_modifier(
    defs: &PackDefs,
    world: &mut ecs::World,
    actor_id: &ActorId,
    id: &str,
    add: i64,
    ticks: u64,
) -> Result<(), Reason> {
    let def = defs.modifiers.get(id).ok_or(Reason::UnknownId)?;
    let meter_def = defs.get_meter_def(entity::IdRef::Actor(actor_id), &def.meter_id);
    meter_def.ok_or(Reason::UnknownId)?;
    let now = world.world_time;
    let modifier = world.actors().get::<Modifier>(actor_id).get(id);
    let mut next = modifier.cloned().unwrap_or_else(|| Modifier {
        meter_id: def.meter_id.clone(),
        until: now,
        max_ticks: 0,
        stacks: Vec::new(),
    });
    modifier::stack(def, &mut next, add, ticks, now);
    (world.actors_mut().get_mut::<Modifier>(actor_id)).set(id, Some(next))
}

/// Move the intent's own actor from `from` to `to`, a place or the exit they walk. A PC moves
/// only while a player is seated.
fn move_to(
    defs: &PackDefs,
    world: &mut ecs::World,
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
    world: &mut ecs::World,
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
    world.count_memory_write()?;
    ecs::sort_unique(&mut tags);
    world.push_memory(MemoryLine {
        round_index: world.round_index,
        actor_id: actor_id.clone(),
        intent_id: intent.id.clone(),
        tags,
        text,
    });
    Ok(())
}
