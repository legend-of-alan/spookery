//! Which habits an NPC may run this round, their scores, and the choices they leave open.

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
use spookery_protocol::{HabitScore, NpcDecision, NpcDecisionReason};

/// Acts after which the engine runs no more of an NPC's habits in one idle act window.
const IDLE_ACTS_PER_WINDOW: u32 = 3;
/// Ticks in one idle act window. An NPC's idle act count resets when a window ends.
pub(crate) const IDLE_ACT_WINDOW_TICKS: u64 = 1440;
/// Acts after which the engine runs no more of an NPC's habits in one live act window.
const LIVE_ACTS_PER_WINDOW: u32 = 6;
/// Ticks in one live act window. An NPC's live act count resets when a window ends.
pub(crate) const LIVE_ACT_WINDOW_TICKS: u64 = 60;

/// What one NPC's habits came to this round.
pub(crate) struct Choice {
    /// The habit it runs, its target not yet stamped, if any can run.
    pub intent: Option<Intent>,
    pub decision: Option<Decision>,
}

/// A choice an NPC's habits left open beside a present player: none of them could run, or two or
/// more shared the top score. Returned from a round to the host.
pub struct Decision {
    /// The choice as the GM reads it.
    pub npc_decision: NpcDecision,
    /// The round the NPC last acted in before this one, 0 when it has not acted.
    pub last_act_round: u64,
}

/// The choice of each NPC the engine may move now that has habits and no verb in `queue` from the
/// GM.
pub(crate) fn choose(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    queue: &[Intent],
) -> Vec<Choice> {
    let has_gm_intent = |actor_id: &ActorId| {
        (queue.iter())
            .any(|intent| intent.source == Source::Gm && intent.actor_id.as_ref() == Some(actor_id))
    };
    let actors = world.reader().query::<&component::ControlType>();
    let choices = actors.iter().filter_map(|(entity_id, _)| match entity_id {
        entity::Id::Actor(actor_id) if !has_gm_intent(actor_id) => {
            choose_for(defs, world, presence, actor_id)
        }
        _ => None,
    });
    choices.collect()
}

/// `actor_id`'s choice: the habit with the top score among those the gate admits, whose effects
/// expand and whose factors can be read. The world's seed picks between habits that share it.
fn choose_for(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: &ActorId,
) -> Option<Choice> {
    let area_id = find_eligible_area(defs, world, presence, actor_id)?;
    let habits = defs.rules.list_habits(actor_id);
    if habits.is_empty() {
        return None;
    }
    let scored_intents = habits.into_iter().filter_map(|rule| {
        let intent = Intent::habit(&world.world_id, world.round_index, actor_id, &rule.local_id);
        let context = Context::new(defs, world, presence, &intent);
        gate::admit(&context, rule, None).ok()?;
        expansion::preview(&context, rule).ok()?;
        let score = compute_score(&context, &rule.factors).ok()?;
        Some((score, intent))
    });
    let mut top_score = i64::MIN;
    let mut top_intents = Vec::new();
    for (score, intent) in scored_intents {
        if score > top_score {
            top_intents.clear();
        }
        if score >= top_score {
            top_score = score;
            top_intents.push(intent);
        }
    }
    let intent = (top_intents.iter())
        .min_by_key(|intent| build_tie_key(world, actor_id, &intent.verb_id))
        .cloned();
    let reason = match top_intents.len() {
        0 => Some(NpcDecisionReason::NoHabit),
        1 => None,
        _ => Some(NpcDecisionReason::Tie),
    };
    let decision = (reason.filter(|_| is_player_in(world, presence, area_id))).map(|reason| {
        let entity_id = entity::Id::Actor(actor_id.clone());
        let act = world.reader().get::<component::Act>(&entity_id).get();
        let top_habits = top_intents.into_iter().map(|intent| HabitScore {
            habit_id: intent.verb_id,
            score: top_score,
        });
        Decision {
            npc_decision: NpcDecision {
                actor_id: actor_id.to_string(),
                area_id: area_id.to_string(),
                reason,
                top_habits: top_habits.collect(),
                chosen_habit_id: intent.as_ref().map(|intent| intent.verb_id.clone()),
            },
            last_act_round: act.last_act_round,
        }
    });
    Some(Choice { intent, decision })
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

/// The area of an NPC the engine may run a habit of on its own this round, `None` when it may not:
/// its idle profile allows it, it is free, and its act window has room.
fn find_eligible_area<'w>(
    defs: &PackDefs,
    world: &'w ecs::World<Save>,
    presence: &Presence,
    npc_id: &ActorId,
) -> Option<&'w AreaId> {
    let entity_id = entity::Id::Actor(npc_id.clone());
    let reader = world.reader();
    let idle_profile = defs.cast.get(npc_id).and_then(|def| def.idle.as_ref());
    if !idle_profile.is_some_and(|profile| profile.eligible)
        || reader.get::<component::ControlType>(&entity_id).is_pc()
    {
        return None;
    }
    let act = reader.get::<component::Act>(&entity_id);
    let act_state = act.get();
    let has_room = if presence.players == 0 {
        act_state.idle_acts_this_window < IDLE_ACTS_PER_WINDOW
    } else {
        act_state.live_acts_this_window < LIVE_ACTS_PER_WINDOW
    };
    let is_free = !act.is_busy(world.world_time) && act_state.last_act_round != world.round_index;
    let area_id = reader.get::<component::Area>(&entity_id).get();
    area_id.filter(|_| is_free && has_room)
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
