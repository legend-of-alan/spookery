//! Which habit an NPC runs this round, by the scores of those it may run.

use std::cmp::Reverse;

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::rule::Factor;
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::hash::compute_blake2s_256;
use crate::intent::{Intent, Source, Target};
use crate::rules::cond;
use crate::rules::context::Context;
use crate::rules::expansion;
use crate::rules::expr::eval;
use crate::rules::gate;
use crate::Reason;

/// Acts after which the engine runs no more of an NPC's habits in one idle act window.
const IDLE_ACTS_PER_WINDOW: u32 = 3;
/// Ticks in one idle act window. An NPC's idle act count resets when a window ends.
pub(crate) const IDLE_ACT_WINDOW_TICKS: u64 = 1440;
/// Acts after which the engine runs no more of an NPC's habits in one live act window.
const LIVE_ACTS_PER_WINDOW: u32 = 6;
/// Ticks in one live act window. An NPC's live act count resets when a window ends.
pub(crate) const LIVE_ACT_WINDOW_TICKS: u64 = 60;

/// The habit each NPC the engine may move now runs, unless the GM queued it a verb in `queue`. Its
/// target is not yet stamped. The round starts at `world_time_before`.
pub(crate) fn choose(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    world_time_before: u64,
    queue: &[Intent],
) -> Vec<Intent> {
    let has_gm_verb = |actor_id: &ActorId| {
        queue.iter().any(|intent| {
            intent.source == Source::Gm
                && intent.has_verb()
                && intent.actor_id.as_ref() == Some(actor_id)
        })
    };
    let actors = world.reader().query::<&component::ControlType>();
    let intents = actors.iter().filter_map(|(entity_id, _)| match entity_id {
        entity::Id::Actor(actor_id)
            if is_eligible(defs, world, presence, world_time_before, actor_id)
                && !has_gm_verb(actor_id) =>
        {
            choose_for(defs, world, presence, actor_id)
        }
        _ => None,
    });
    intents.collect()
}

/// `actor_id`'s habit with the top score among those the gate admits, whose effects expand and
/// whose factors can be read. The world's seed picks between habits that share it.
fn choose_for(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: &ActorId,
) -> Option<Intent> {
    let habits = defs.rules.list_habits(actor_id).into_iter();
    let scored_intents = habits.filter_map(|rule| {
        let intent = Intent::habit(&world.world_id, world.round_index, actor_id, &rule.local_id);
        let context = Context::new(defs, world, presence, &intent);
        gate::admit(&context, rule, None).ok()?;
        expansion::preview(&context, rule).ok()?;
        let score = compute_score(&context, &rule.factors).ok()?;
        Some((score, intent))
    });
    let top_intent = scored_intents.min_by_key(|(score, intent)| {
        (
            Reverse(*score),
            build_tie_key(world, actor_id, &intent.verb_id),
        )
    });
    top_intent.map(|(_, intent)| intent)
}

/// The weights of the `factors` whose conditions hold, added up. It rolls no dice.
fn compute_score(context: &Context, factors: &[Factor]) -> Result<i64, Reason> {
    factors.iter().try_fold(0i64, |score, factor| {
        if cond::find_unmet(context, &factor.if_)?.is_some() {
            return Ok(score);
        }
        let weight = eval::eval(context, &factor.weight)?;
        score.checked_add(weight).ok_or(Reason::OutOfRange)
    })
}

/// The key that orders `actor_id`'s habits with the same score this round, the lowest first. No
/// roll reads it.
fn build_tie_key(world: &ecs::World<Save>, actor_id: &ActorId, habit_id: &str) -> [u8; 32] {
    let (seed, round_index) = (&world.seed, world.round_index);
    compute_blake2s_256(format!("{seed}|{round_index}|{actor_id}|{habit_id}").as_bytes())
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

/// Whether the engine may run a habit of the NPC on its own in the round that starts at
/// `world_time_before`: its idle profile allows it, it is free, the GM does not hold it, it is in an
/// area, and its act window has room.
fn is_eligible(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    world_time_before: u64,
    npc_id: &ActorId,
) -> bool {
    let entity_id = entity::Id::Actor(npc_id.clone());
    let reader = world.reader();
    let idle_profile = defs.cast.get(npc_id).and_then(|def| def.idle.as_ref());
    if !idle_profile.is_some_and(|profile| profile.eligible)
        || reader.get::<component::ControlType>(&entity_id).is_pc()
    {
        return false;
    }
    let act = reader.get::<component::Act>(&entity_id);
    let act_state = act.get();
    let has_room = if presence.players == 0 {
        act_state.idle_acts_this_window < IDLE_ACTS_PER_WINDOW
    } else {
        act_state.live_acts_this_window < LIVE_ACTS_PER_WINDOW
    };
    let is_free = !act.is_busy(world.world_time) && act_state.last_act_round != world.round_index;
    let is_held = act.find_hold_end(world_time_before).is_some();
    let is_in_area = (reader.get::<component::Area>(&entity_id).get()).is_some();
    is_free && !is_held && is_in_area && has_room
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
