//! Parsing the words a pack line names an entity with, and resolving each for an intent.

use crate::entity;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::ActorId;
use crate::intent::Target;
use crate::rules::context::Context;
use crate::Reason;

impl pack_defs::grammar::Actor {
    /// Reads an actor word: `self`, `target` or a cast id. An entity word that is not an actor, such
    /// as `world` or `here`, is refused.
    pub(crate) fn parse(word: &str) -> Result<Self, String> {
        match pack_defs::grammar::Object::parse(word)? {
            pack_defs::grammar::Object::Actor(actor) => Ok(actor),
            _ => Err(format!(
                "'{word}' is not an actor; name self, target or a cast id"
            )),
        }
    }

    /// The actor this word names for `context`'s intent: the one acting, the verb's target, or
    /// an actor by id. A target that is a place, a path or an item names no actor, so it is
    /// `UNKNOWN_ID`.
    pub(crate) fn resolve_actor_id<'a>(
        &'a self,
        context: &Context<'_, 'a>,
    ) -> Result<&'a ActorId, Reason> {
        match self {
            Self::Self_ => context.intent.actor_id.as_ref().ok_or(Reason::Schema),
            Self::Target => match &context.intent.target {
                Target::Actor(id) => Ok(id),
                Target::Empty => Err(Reason::Schema),
                Target::Place(_) | Target::Path(_) | Target::Item(_) => Err(Reason::UnknownId),
            },
            Self::Id(id) => Ok(id),
        }
    }
}

impl pack_defs::grammar::Object {
    /// Reads an entity word: `self`, `target`, `here`, `world`, `place:<id>`, `path:<id>`,
    /// `story:<id>` or a cast id. It refuses `subject`, an empty word and the selector
    /// words retired packs wrote as entities; the error is the refusal a pack author reads.
    pub(crate) fn parse(word: &str) -> Result<Self, String> {
        if let Some(place_id) = word.strip_prefix("place:") {
            if place_id.is_empty() {
                return Err("place: needs an id".to_string());
            }
            return Ok(Self::Place(place_id.into()));
        }
        if let Some(story_id) = word.strip_prefix("story:") {
            if story_id.is_empty() {
                return Err("story: needs an id".to_string());
            }
            return Ok(Self::Story(story_id.into()));
        }
        if let Some(path_id) = word.strip_prefix("path:") {
            if path_id.is_empty() {
                return Err("path: needs an id".to_string());
            }
            return Ok(Self::Path(path_id.into()));
        }
        match word {
            "self" => Ok(Self::Actor(pack_defs::grammar::Actor::Self_)),
            "target" => Ok(Self::Actor(pack_defs::grammar::Actor::Target)),
            "here" => Ok(Self::Here),
            "world" => Ok(Self::World),
            "subject" => Err(
                "'subject' is not an owner; use self, or target for the verb's target".to_string(),
            ),
            "" | "token" | "first_rate" | "rate" | "first_drift" | "toward_target"
            | "first_known" | "first_listener" | "keep" | "first_due_note" | "first_owned" => {
                Err(format!("'{word}' is not an owner"))
            }
            actor_id => Ok(Self::Actor(pack_defs::grammar::Actor::Id(actor_id.into()))),
        }
    }

    /// The entity whose meter, flag or item this word names for `context`'s intent: `here` and
    /// `place:` are a place, `path:` is a path, `story:` is a story, `world` is the world,
    /// `target` on a verb whose target is a path is that path, and anyone else is an actor.
    pub(crate) fn resolve_entity_id(&self, context: &Context) -> Result<entity::Id, Reason> {
        match self {
            Self::World => Ok(entity::Id::World),
            Self::Story(id) => Ok(entity::Id::Story(id.clone())),
            Self::Path(id) => Ok(entity::Id::Path(id.clone())),
            Self::Place(id) => Ok(entity::Id::Place(id.clone())),
            Self::Here => Ok(entity::Id::Place(context.resolve_actor_place_id()?.into())),
            Self::Actor(pack_defs::grammar::Actor::Target) => match &context.intent.target {
                Target::Path(id) => Ok(entity::Id::Path(id.clone())),
                _ => Ok(entity::Id::Actor(
                    pack_defs::grammar::Actor::Target
                        .resolve_actor_id(context)?
                        .clone(),
                )),
            },
            Self::Actor(actor) => Ok(entity::Id::Actor(actor.resolve_actor_id(context)?.clone())),
        }
    }
}
