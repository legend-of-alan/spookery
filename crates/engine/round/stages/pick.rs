//! Take queued intents and habits, in the order this round will try them, and pick each one's
//! rule. The gate runs at queue and start; the attempt rolls when the verb lands.

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::rule::{Rule, TargetKind};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::{Intent, Source, Target};
use crate::rules::context::Context;
use crate::rules::effect;
use crate::rules::expansion;
use crate::rules::gate;
use crate::rules::habits::{self, is_player_in};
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

/// The most intents one round tries. An intent past it is refused `BUDGET`.
const MAX_INTENTS: usize = 12;

/// The queue and the habits, stamped, in priority order, cut to `MAX_INTENTS`, each with its
/// rule. Each intent past the cut is refused `BUDGET`. A hold or release sent alone is no
/// candidate.
pub(crate) fn run<'r>(round: &mut round::Round<'r>, queue: &[Intent]) -> Vec<Candidate<'r>> {
    let (defs, presence) = (round.defs, round.presence);
    let queued_verbs = queue.iter().filter(|intent| intent.has_verb());
    let mut intents: Vec<Intent> = queued_verbs.cloned().collect();
    intents.extend(habits::choose(defs, &round.world, presence, queue));
    for intent in &mut intents {
        stamp_target(defs, &round.world, presence, intent);
    }
    intents.sort_by_cached_key(|intent| build_priority(defs, &round.world, presence, intent));
    let limit = MAX_INTENTS.min(intents.len());
    for intent in intents.split_off(limit) {
        let refusal = gate::Refusal::new(&intent, Reason::Budget);
        start::refuse(round, &intent, refusal);
    }
    intents
        .into_iter()
        .map(|intent| Candidate {
            resolution: resolve(defs, &round.world, presence, &intent),
            intent,
        })
        .collect()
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

/// Fill an empty target from a preview of the intent's effects, an area it moves to, and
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
            if let effect::Kind::Move { to_area_id, .. } = &effect.kind {
                intent.target = Target::Area(to_area_id.clone());
            }
        }
        if let effect::Kind::Note { to_ids, .. } = &effect.kind {
            intent.args.message_to = Some(to_ids.clone());
        }
    }
}

/// Who acts first: players, then the GM's intents, then habits. Within each, an intent that touches
/// a present player goes first, then the shuffle key decides.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Priority {
    source: SourceRank,
    touch: TouchRank,
    shuffle: [u8; 32],
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SourceRank {
    Player,
    Gm,
    Habit,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum TouchRank {
    PresentPlayer,
    Other,
}

/// Among intents of one source and touch rank, a PC's go first and keep the queue order. NPCs'
/// shuffle.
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
    let source = match intent.source {
        Source::Player => SourceRank::Player,
        Source::Gm => SourceRank::Gm,
        Source::Engine => SourceRank::Habit,
    };
    let shuffle = match &intent.actor_id {
        Some(id) if !is_pc(id) => build_shuffle_key(&world.seed, world.round_index, id),
        _ => [0u8; 32],
    };
    let touch = if touches_present_player(defs, world, presence, intent) {
        TouchRank::PresentPlayer
    } else {
        TouchRank::Other
    };
    Priority {
        source,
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
        Target::Area(area_id) => is_player_in(world, presence, area_id),
        Target::Exit(exit_id) => intent
            .actor_id
            .clone()
            .map(entity::Id::Actor)
            .and_then(|id| world.reader().get::<component::Area>(&id).get())
            .and_then(|area_id| defs.areas.get(area_id)?.get_exit(exit_id))
            .is_some_and(|exit| is_player_in(world, presence, &exit.to_area_id)),
        _ => false,
    };
    let message_hit = intent
        .args
        .message_to
        .as_ref()
        .is_some_and(|ids| ids.iter().any(|id| present.iter().any(|actor| actor == id)));
    target_hit || message_hit
}
