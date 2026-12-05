//! Take queued intents and habits, in the order this round will try them, and pick each one's
//! rule. The gate runs at queue and start; the attempt rolls when the verb lands.

use std::collections::BTreeSet;

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::rule::{Rule, TargetKind};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::{Intent, Target};
use crate::rules::context::Context;
use crate::rules::effect;
use crate::rules::expansion;
use crate::rules::gate;
use crate::rules::habits::{self, is_player_at};
use crate::Reason;

use crate::round;
use crate::round::dice::build_shuffle_key;
use crate::round::stages::start;

/// One candidate and how pick left it for start.
pub(crate) struct Candidate<'d> {
    pub intent: Intent,
    pub resolution: Resolution<'d>,
}

/// How pick left an intent for start.
pub(crate) enum Resolution<'d> {
    /// Picked against the state. Start admits `rule` again against the round's world when it
    /// starts, then pays for and expands it, so a verb pays the cost of the rule it picked.
    Ready { rule: &'d Rule },
    /// A player's `cancel`, which runs no rule.
    Cancel,
    /// No rule picked: journaled, and told to a player.
    Refused(gate::Refusal),
}

/// The queue and the habits, stamped, in priority order, cut to the budget, each with its rule.
/// Each intent past the cut is refused `BUDGET`.
pub(crate) fn run<'r>(
    round: &mut round::Round<'r>,
    queue: &[Intent],
) -> Result<Vec<Candidate<'r>>, Reason> {
    let (defs, presence) = (round.defs, round.presence);
    let mut intents = queue.to_vec();
    intents.extend(habits::build_intents(defs, &round.world, presence));
    for intent in &mut intents {
        stamp_target(defs, &round.world, presence, intent);
    }
    intents.sort_by_cached_key(|intent| build_priority(defs, &round.world, presence, intent));
    check_unique_ids(&intents)?;
    let limit = (defs.budget.max_intents_applied as usize).min(intents.len());
    for intent in intents.split_off(limit) {
        let refusal = gate::Refusal::new(&intent, Reason::Budget);
        start::refuse(round, &intent, refusal);
    }
    Ok(intents
        .into_iter()
        .map(|intent| Candidate {
            resolution: resolve(defs, &round.world, presence, &intent),
            intent,
        })
        .collect())
}

fn resolve<'d>(
    defs: &'d PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    intent: &Intent,
) -> Resolution<'d> {
    if gate::is_cancel(intent) {
        return Resolution::Cancel;
    }
    match gate::pick_rule(&Context::new(defs, world, presence, intent)) {
        Ok(rule) => Resolution::Ready { rule },
        Err(refusal) => Resolution::Refused(refusal),
    }
}

/// Fill an empty target from a preview of the intent's effects, a place it moves to, and
/// its note recipients, so priority sees what it touches. A verb
/// with no target keeps it empty: a filled one would make the gate refuse `SCHEMA`.
fn stamp_target(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    intent: &mut Intent,
) {
    let (verb_id, target_id) = (&intent.verb_id, gate::read_actor_or_item_id(&intent.target));
    let Some(actor_id) = &intent.actor_id else {
        return;
    };
    let Ok(rule) = gate::pick(defs, world, actor_id, intent.source, verb_id, target_id) else {
        return;
    };
    let context = Context::new(defs, world, presence, intent);
    let Ok(effects) = expansion::preview(&context, rule) else {
        return;
    };
    let keeps_empty = matches!(
        &rule.kind,
        pack_defs::rule::Kind::Verb {
            target: TargetKind::None,
            ..
        }
    );
    for effect in &effects {
        if !keeps_empty && intent.target == Target::Empty {
            if let effect::Kind::Move {
                to: component::Position::Place(to),
                ..
            } = &effect.kind
            {
                intent.target = Target::Place(to.clone());
            }
        }
        if let effect::Kind::Note { to_ids, .. } = &effect.kind {
            intent.args.message_to = Some(to_ids.clone());
        }
    }
}

/// Refuse `SCHEMA` when a GM-chosen id equals a habit's: the one way two intents share an id.
fn check_unique_ids(intents: &[Intent]) -> Result<(), Reason> {
    let mut seen = BTreeSet::new();
    for intent in intents {
        if !seen.insert(&intent.id) {
            return Err(Reason::Schema);
        }
    }
    Ok(())
}

/// Who acts first: players, then an intent that touches a present player, then the shuffle.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Priority {
    actor: ActorRank,
    touch: TouchRank,
    shuffle: [u8; 32],
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ActorRank {
    Player,
    Npc,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum TouchRank {
    PresentPlayer,
    Other,
}

/// Player lines that share a priority keep the queue order. NPC ties shuffle.
fn build_priority(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    intent: &Intent,
) -> Priority {
    let is_pc = |id: &ActorId| {
        let entity_id = entity::Id::Actor(id.clone());
        (world.reader().get::<component::ControlType>(&entity_id)).is_pc()
    };
    let (actor, shuffle) = match &intent.actor_id {
        Some(id) if is_pc(id) => (ActorRank::Player, [0u8; 32]),
        Some(id) => (
            ActorRank::Npc,
            build_shuffle_key(&world.seed, world.round_index, id),
        ),
        None => (ActorRank::Npc, [0u8; 32]),
    };
    let touch = if touches_present_player(defs, world, presence, intent) {
        TouchRank::PresentPlayer
    } else {
        TouchRank::Other
    };
    Priority {
        actor,
        touch,
        shuffle,
    }
}

fn touches_present_player(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    intent: &Intent,
) -> bool {
    let present = &presence.actors_present;
    let target_hit = match &intent.target {
        Target::Actor(id) => present.contains(id),
        Target::Item(id) => present.iter().any(|actor| *actor == **id),
        Target::Place(place_id) => is_player_at(world, presence, place_id.as_str()),
        Target::Path(path_id) => intent
            .actor_id
            .clone()
            .map(entity::Id::Actor)
            .and_then(|id| world.reader().get::<component::Position>(&id).place_id())
            .and_then(|place_id| defs.paths.get(path_id)?.get_exit_from(place_id.as_str()))
            .is_some_and(|exit| is_player_at(world, presence, exit.to_place_id().as_str())),
        _ => false,
    };
    let message_hit = intent
        .args
        .message_to
        .as_ref()
        .is_some_and(|ids| ids.iter().any(|id| present.iter().any(|actor| actor == id)));
    target_hit || message_hit
}
