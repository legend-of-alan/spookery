//! The walks over conditions, whether they hold, and the comparison they and `crosses:` make.

use crate::ecs::component::Note;
use crate::ecs::entity::globals;
use crate::ecs::{self, component, Presence};
use crate::intent::{Intent, Source, Target};
use crate::pack_defs;
use crate::pack_defs::cond::Cond;
use crate::pack_defs::entity::ActorId;
use crate::pack_defs::expr::Expr;
use crate::pack_defs::PackDefs;
use crate::rules::context::Context;
use crate::rules::expr::eval;
use crate::rules::meter;
use crate::Reason;

impl Cond {
    /// Calls `visit` on every leaf condition, walking into `all`, `any` and `not`.
    pub(crate) fn visit<'a>(&'a self, mut visit: impl FnMut(&'a Cond)) {
        fn walk<'a>(cond: &'a Cond, visit: &mut impl FnMut(&'a Cond)) {
            match cond {
                Cond::All(inner) | Cond::Any(inner) => {
                    for cond in inner {
                        walk(cond, visit);
                    }
                }
                Cond::Not(inner) => walk(inner, visit),
                leaf => visit(leaf),
            }
        }
        walk(self, &mut visit);
    }

    /// Every number a leaf holds: an item count, a meter or player value, a cycle's bounds,
    /// walking into `all`, `any` and `not`.
    pub(crate) fn collect_exprs(&self) -> Vec<&Expr> {
        let mut exprs = Vec::new();
        self.visit(|cond| match cond {
            Cond::HasItem { count: value, .. }
            | Cond::Meter { value, .. }
            | Cond::Players { value, .. } => exprs.push(value),
            Cond::Cycle { from, to, .. } => exprs.extend([from, to]),
            _ => {}
        });
        exprs
    }
}

/// Every condition holds. A failed `has_item` is [`Reason::MissingItem`].
pub(crate) fn eval_all(context: &Context, conds: &[Cond]) -> Result<(), Reason> {
    for cond in conds {
        if !holds(context, cond)? {
            return Err(classify_refusal(cond));
        }
    }
    Ok(())
}

/// Whether `conds` hold for `actor_id` doing `verb` to `target`. `help`, exit locks and an
/// NPC's habit list read an `if` this way: they have no intent, so they read it against a
/// probe with no id.
pub(crate) fn eval_if(
    defs: &PackDefs,
    world: &ecs::World,
    presence: &Presence,
    actor_id: &ActorId,
    verb: &str,
    target: Target,
    conds: &[Cond],
) -> bool {
    let probe = Intent::new(
        String::new(),
        world.round_index,
        Some(actor_id.clone()),
        Source::Player,
        verb,
        target,
    );
    eval_all(&Context::new(defs, world, presence, &probe), conds).is_ok()
}

fn classify_refusal(cond: &Cond) -> Reason {
    match cond {
        Cond::HasItem { .. } => Reason::MissingItem,
        Cond::All(inner) | Cond::Any(inner) => inner
            .first()
            .map(classify_refusal)
            .unwrap_or(Reason::NotInSpec),
        Cond::Not(inner) => classify_refusal(inner),
        _ => Reason::NotInSpec,
    }
}

fn holds(context: &Context, cond: &Cond) -> Result<bool, Reason> {
    let world = context.world;
    match cond {
        Cond::HasItem { subject, id, count } => {
            let actor_id = subject.resolve_actor_id(context)?;
            let item_id = context.resolve_item_id(id)?;
            let items = world.actors().get::<component::Item>(actor_id);
            Ok(i64::from(items.get(&item_id).copied().unwrap_or(0)) >= eval::eval(context, count)?)
        }
        Cond::Wielding { subject, id } => {
            let actor_id = subject.resolve_actor_id(context)?;
            let item_id = context.resolve_item_id(id)?;
            let wielded_id = world.actors().get::<component::WieldedItem>(actor_id).get();
            Ok(wielded_id.is_some_and(|wielded_id| wielded_id == item_id))
        }
        Cond::Meter { of, id, op, value } => {
            let entity_id = of.resolve_entity_id(context)?;
            let current = meter::read_value(context.defs, world, &entity_id, id)?;
            let bound = eval::eval(context, value)?;
            Ok(op.holds(current, bound))
        }
        Cond::Flag { of, id, is } => {
            let entity_id = of.resolve_entity_id(context)?;
            let flags = world.entities().get::<component::Flag>(&entity_id);
            Ok(flags.contains(id) == *is)
        }
        Cond::At { subject, place_id } => {
            let actor_id = subject.resolve_actor_id(context)?;
            let position = world.actors().get::<component::Place>(actor_id).get();
            Ok(position.is_some_and(|position| position.is_at(place_id)))
        }
        Cond::Cycle { id, from, to } => {
            let cycles = &context.defs.budget.cycles;
            let length_ticks = *cycles.get(id).ok_or(Reason::UnknownId)?;
            let eval_tick = |expr| -> Result<u64, Reason> {
                build_cycle_tick(eval::eval(context, expr)?, length_ticks).ok_or(Reason::OutOfRange)
            };
            let tick = world.world_time % length_ticks;
            Ok(is_in_window(eval_tick(from)?, eval_tick(to)?, tick))
        }
        Cond::Players { op, value } => {
            let players = i64::from(context.presence.players);
            Ok(op.holds(players, eval::eval(context, value)?))
        }
        Cond::NoteExists(id) => Ok(world.globals().get::<Note>(&globals::Id).contains(id)),
        Cond::All(inner) => {
            for cond in inner {
                if !holds(context, cond)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Cond::Any(inner) => {
            for cond in inner {
                if holds(context, cond)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Cond::Not(inner) => Ok(!holds(context, inner)?),
    }
}

/// `bound` as a tick of a cycle `length` ticks long, when it is not negative and below the
/// length. Load checks a constant bound with it, and play a bound read from a meter.
pub(crate) fn build_cycle_tick(bound: i64, length: u64) -> Option<u64> {
    u64::try_from(bound).ok().filter(|tick| *tick < length)
}

fn is_in_window(start: u64, end: u64, tick: u64) -> bool {
    if start < end {
        start <= tick && tick < end
    } else if start > end {
        tick >= start || tick < end
    } else {
        false
    }
}

impl pack_defs::cond::Op {
    pub(crate) fn parse(word: &str) -> Option<Self> {
        match word {
            "<" => Some(Self::Lt),
            "<=" => Some(Self::Le),
            "==" => Some(Self::Eq),
            ">=" => Some(Self::Ge),
            ">" => Some(Self::Gt),
            _ => None,
        }
    }

    pub(crate) fn holds(self, left: i64, right: i64) -> bool {
        match self {
            Self::Lt => left < right,
            Self::Le => left <= right,
            Self::Eq => left == right,
            Self::Ge => left >= right,
            Self::Gt => left > right,
        }
    }
}
