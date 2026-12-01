//! Take queued intents and habits, in the order this round will try them, and pick each one's
//! rule. The gate runs at queue and start; the attempt rolls when the verb lands.

use std::collections::BTreeSet;

use crate::canon::Canon;
use crate::ecs::{self, component, Presence};
use crate::intent::{Intent, Target};
use crate::pack_defs;
use crate::pack_defs::entity::ActorId;
use crate::pack_defs::rule::{Rule, TargetKind};
use crate::rules::context::Context;
use crate::rules::effect;
use crate::rules::expand;
use crate::rules::gate;
use crate::rules::habits::{self, is_player_at};
use crate::Reason;

use crate::round;
use crate::round::dice::build_shuffle_key;
use crate::round::stages::apply;

/// One candidate and how pick left it for apply.
pub(crate) struct Candidate<'c> {
    pub intent: Intent,
    pub resolution: Resolution<'c>,
}

/// How pick left an intent for apply.
pub(crate) enum Resolution<'c> {
    /// Picked against the state. Apply admits `rule` again against the round's world when it
    /// starts, then pays for and expands it, so a verb pays the cost of the rule it picked.
    Ready { rule: &'c Rule },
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
    let (canon, presence) = (round.canon, round.presence);
    let mut intents = queue.to_vec();
    intents.extend(habits::build_intents(canon, round.world, presence));
    for intent in &mut intents {
        stamp_target(canon, round.world, presence, intent);
    }
    intents.sort_by_cached_key(|intent| build_priority(canon, round.world, presence, intent));
    check_unique_ids(&intents)?;
    let limit = (canon.budget.max_intents_applied as usize).min(intents.len());
    for intent in intents.split_off(limit) {
        let refusal = gate::Refusal::new(&intent, Reason::Budget);
        apply::refuse(round, &intent, refusal);
    }
    Ok(intents
        .into_iter()
        .map(|intent| Candidate {
            resolution: resolve(canon, round.world, presence, &intent),
            intent,
        })
        .collect())
}

fn resolve<'c>(
    canon: &'c Canon,
    world: &ecs::World,
    presence: &Presence,
    intent: &Intent,
) -> Resolution<'c> {
    if gate::is_cancel(intent) {
        return Resolution::Cancel;
    }
    match gate::pick_rule(&Context::new(canon, world, presence, intent)) {
        Ok(rule) => Resolution::Ready { rule },
        Err(refusal) => Resolution::Refused(refusal),
    }
}

/// Fill an empty target from a preview of the intent's effects, a place it moves to, and
/// its note recipients, so priority sees what it touches. A verb
/// with no target keeps it empty: a filled one would make the gate refuse `SCHEMA`.
fn stamp_target(canon: &Canon, world: &ecs::World, presence: &Presence, intent: &mut Intent) {
    let (verb, hint) = (&intent.verb_id, gate::read_hint(&intent.target));
    let Some(actor_id) = &intent.actor_id else {
        return;
    };
    let Ok(rule) = gate::pick(canon, world, actor_id, intent.source, verb, hint) else {
        return;
    };
    let context = Context::new(canon, world, presence, intent);
    let Ok(effects) = expand::preview(&context, rule) else {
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
                to: component::ActorLocation::Place(to),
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
    canon: &Canon,
    world: &ecs::World,
    presence: &Presence,
    intent: &Intent,
) -> Priority {
    let is_pc = |id: &ActorId| world.actors().get::<component::ControlType>(id).is_pc();
    let (actor, shuffle) = match &intent.actor_id {
        Some(id) if is_pc(id) => (ActorRank::Player, [0u8; 32]),
        Some(id) => (
            ActorRank::Npc,
            build_shuffle_key(&world.seed, world.round_index, id),
        ),
        None => (ActorRank::Npc, [0u8; 32]),
    };
    let touch = if touches_present_player(canon, world, presence, intent) {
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
    canon: &Canon,
    world: &ecs::World,
    presence: &Presence,
    intent: &Intent,
) -> bool {
    let present = &presence.actors_present;
    let target_hit = match &intent.target {
        Target::Actor(id) => present.contains(id),
        Target::Item(id) => present.iter().any(|actor| *actor == **id),
        Target::Place(place) => is_player_at(world, presence, place.as_str()),
        Target::Path(path_id) => intent
            .actor_id
            .as_ref()
            .and_then(|actor_id| world.actors().get::<component::Place>(actor_id).place_id())
            .and_then(|place_id| canon.paths.get(path_id)?.get_exit_from(place_id.as_str()))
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
