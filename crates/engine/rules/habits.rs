//! Which habits an NPC may run this round.

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::{Intent, Target};
use crate::rules::cond;
use crate::rules::context::Context;
use crate::rules::expansion;
use crate::rules::gate;

/// Acts after which the engine runs no more of an NPC's habits in one idle act window.
const IDLE_ACTS_PER_WINDOW: u32 = 3;
/// Ticks in one idle act window. An NPC's idle act count resets when a window ends.
pub(crate) const IDLE_ACT_WINDOW_TICKS: u64 = 1440;
/// Acts after which the engine runs no more of an NPC's habits in one live act window.
const LIVE_ACTS_PER_WINDOW: u32 = 6;
/// Ticks in one live act window. An NPC's live act count resets when a window ends.
pub(crate) const LIVE_ACT_WINDOW_TICKS: u64 = 60;

/// One habit intent per NPC whose habit the gate admits, its target not yet stamped.
pub(crate) fn build_intents(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
) -> Vec<Intent> {
    let actors = world.reader().query::<&component::ControlType>();
    let intents = actors.iter().filter_map(|(entity_id, _)| match entity_id {
        entity::Id::Actor(actor_id) => find_intent(defs, world, presence, actor_id),
        _ => None,
    });
    intents.collect()
}

/// For an NPC the engine may move now, the first habit, in file order, that the gate admits
/// and whose effects expand.
fn find_intent(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: &ActorId,
) -> Option<Intent> {
    if !is_eligible(defs, world, presence, actor_id) {
        return None;
    }
    let habits = defs.rules.list_habits(actor_id);
    habits.into_iter().find_map(|rule| {
        let intent = Intent::habit(&world.world_id, world.round_index, actor_id, &rule.local_id);
        let context = Context::new(defs, world, presence, &intent);
        let runs =
            gate::admit(&context, rule, None).is_ok() && expansion::preview(&context, rule).is_ok();
        runs.then_some(intent)
    })
}

/// This NPC's habits whose `if` holds, for its view.
pub(crate) fn list_whose_if_holds(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    npc_id: &ActorId,
) -> Vec<String> {
    let habits = defs.rules.list_habits(npc_id).into_iter();
    habits
        .filter(|rule| {
            let (verb_id, conds) = (&rule.local_id, &rule.if_);
            cond::eval_if(
                defs,
                world,
                presence,
                Some(npc_id),
                verb_id,
                Target::Empty,
                conds,
            )
        })
        .map(|rule| rule.local_id.clone())
        .collect()
}

/// Whether the engine may run one of this NPC's habits on its own this round: its idle
/// profile allows it, it is free, no player in the session is with it, and its act window has room.
fn is_eligible(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    npc_id: &ActorId,
) -> bool {
    let entity_id = entity::Id::Actor(npc_id.clone());
    let reader = world.reader();
    if reader.get::<component::ControlType>(&entity_id).is_pc() {
        return false;
    }
    let idle_profile = defs.cast.get(npc_id).and_then(|def| def.idle.as_ref());
    if !idle_profile.is_some_and(|profile| profile.eligible) {
        return false;
    }
    let act = reader.get::<component::Act>(&entity_id);
    let act_state = act.get();
    let Some(area_id) = reader.get::<component::Area>(&entity_id).get() else {
        return false;
    };
    if act.is_busy(world.world_time) || is_player_in(world, presence, area_id) {
        return false;
    }
    if act_state.last_act_round == world.round_index {
        return false;
    }
    if presence.players == 0 {
        act_state.idle_acts_this_window < IDLE_ACTS_PER_WINDOW
    } else {
        act_state.live_acts_this_window < LIVE_ACTS_PER_WINDOW
    }
}

/// A claimed PC is in `area_id`.
pub(crate) fn is_player_in(
    world: &ecs::World<Save>,
    presence: &Presence,
    area_id: &AreaId,
) -> bool {
    world.list_actor_ids_in(area_id).iter().any(|id| {
        let entity_id = entity::Id::Actor(id.clone());
        let is_pc = (world.reader().get::<component::ControlType>(&entity_id)).is_pc();
        presence.actors_present.contains(id) && is_pc
    })
}
