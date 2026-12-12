//! What a rule is read against.

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, PlaceId};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::Intent;
use crate::rules::expr::eval::LetValue;
use crate::Reason;

/// The defs, the save, who is present, and the intent a rule's conditions, costs and effects read.
/// The defs have a lifetime of their own, so a rule found through them can outlive the borrow of
/// the save.
///
/// The bare name stands beside `std::task::Context`: the engine library has no async code, so
/// that one is never in scope here, and two host files are its only users in the workspace.
pub(crate) struct Context<'d, 'a> {
    pub defs: &'d PackDefs,
    pub world: &'a ecs::World<Save>,
    /// Who is in the session, for the `players:` condition and NPC habits.
    pub presence: &'a Presence,
    pub intent: &'a Intent,
    /// The rule's `let:` values rolled so far, which its numbers read by id.
    pub lets: &'a [LetValue],
}

impl<'d, 'a> Context<'d, 'a> {
    pub(crate) fn new(
        defs: &'d PackDefs,
        world: &'a ecs::World<Save>,
        presence: &'a Presence,
        intent: &'a Intent,
    ) -> Self {
        Self {
            defs,
            world,
            presence,
            intent,
            lets: &[],
        }
    }

    /// This context with `lets` as the `let:` values its numbers read.
    pub(crate) fn with_lets<'b>(&'b self, lets: &'b [LetValue]) -> Context<'d, 'b> {
        Context { lets, ..*self }
    }

    /// The item a rule line's `id:` names: the intent's target token for `target`, or else
    /// `id` itself.
    pub(crate) fn resolve_item_id(&self, id: &str) -> Result<String, Reason> {
        if id == "target" {
            let token = self.intent.target.token();
            return token.map(str::to_string).ok_or(Reason::Schema);
        }
        Ok(id.to_string())
    }

    /// The place the acting actor stands in, which `here` names. A walker is in no place, so it
    /// is `UNKNOWN_ID`.
    pub(crate) fn resolve_actor_place_id(&self) -> Result<&'a str, Reason> {
        let actor_id = self.intent.actor_id.as_ref().ok_or(Reason::Schema)?;
        let entity_id = entity::Id::Actor(actor_id.clone());
        let position = self.world.reader().get::<component::Position>(&entity_id);
        position
            .place_id()
            .map(PlaceId::as_str)
            .ok_or(Reason::UnknownId)
    }
}
