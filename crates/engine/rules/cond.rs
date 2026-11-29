//! Whether the conditions on a rule hold, and the comparison a condition or a `crosses:` makes.

use crate::canon::Canon;
use crate::ecs::component::Note;
use crate::ecs::entity::globals;
use crate::ecs::id::ActorId;
use crate::ecs::{self, component, Presence};
use crate::intent::{Intent, Source, Target};
use crate::rules::context::Context;
use crate::rules::expr::{eval, Expr};
use crate::rules::grammar;
use crate::Reason;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    HasItem {
        subject: grammar::Actor,
        id: String,
        count: Expr,
    },
    Meter {
        of: grammar::Object,
        id: String,
        op: Op,
        value: Expr,
    },
    Flag {
        of: grammar::Object,
        id: String,
        is: bool,
    },
    At {
        subject: grammar::Actor,
        place_id: String,
    },
    /// A tick of cycle `id` in `from..to`, wrapping past the cycle's end when `from > to`.
    Cycle {
        id: String,
        from: Expr,
        to: Expr,
    },
    Players {
        op: Op,
        value: Expr,
    },
    NoteExists(String),
    Wielding {
        subject: grammar::Actor,
        id: String,
    },
    All(Vec<Cond>),
    Any(Vec<Cond>),
    Not(Box<Cond>),
}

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
    canon: &Canon,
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
    eval_all(&Context::new(canon, world, presence, &probe), conds).is_ok()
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
            let id = context.resolve_item_id(id)?;
            let items = world.actors().get::<component::Item>(actor_id);
            Ok(i64::from(items.get(&id).copied().unwrap_or(0)) >= eval::eval(context, count)?)
        }
        Cond::Wielding { subject, id } => {
            let actor_id = subject.resolve_actor_id(context)?;
            let id = context.resolve_item_id(id)?;
            let wielded = world.actors().get::<component::WieldedItem>(actor_id).get();
            Ok(wielded.is_some_and(|wielded| wielded == id))
        }
        Cond::Meter { of, id, op, value } => {
            let entity = of.resolve_entity_id(context)?;
            let current = (world.entities().get::<component::Meter>(&entity)).read_value(id)?;
            let right = eval::eval(context, value)?;
            Ok(op.holds(current, right))
        }
        Cond::Flag { of, id, is } => {
            let entity = of.resolve_entity_id(context)?;
            let flag = world.entities().get::<component::Flag>(&entity);
            Ok(flag.contains(id) == *is)
        }
        Cond::At { subject, place_id } => {
            let actor_id = subject.resolve_actor_id(context)?;
            let at = world.actors().get::<component::Place>(actor_id).get();
            Ok(at.is_some_and(|at| at.is_at(place_id)))
        }
        Cond::Cycle { id, from, to } => {
            let cycles = &context.canon.budget.cycles;
            let length = *cycles.get(id).ok_or(Reason::UnknownId)?;
            let read_tick = |expr| -> Result<u64, Reason> {
                build_cycle_tick(eval::eval(context, expr)?, length).ok_or(Reason::OutOfRange)
            };
            let tick = world.world_time % length;
            Ok(is_in_window(read_tick(from)?, read_tick(to)?, tick))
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Lt,
    Le,
    Eq,
    Ge,
    Gt,
}

impl Op {
    pub(crate) fn parse(word: &str) -> Option<Self> {
        match word {
            "<" => Some(Op::Lt),
            "<=" => Some(Op::Le),
            "==" => Some(Op::Eq),
            ">=" => Some(Op::Ge),
            ">" => Some(Op::Gt),
            _ => None,
        }
    }

    pub(crate) fn holds(self, left: i64, right: i64) -> bool {
        match self {
            Op::Lt => left < right,
            Op::Le => left <= right,
            Op::Eq => left == right,
            Op::Ge => left >= right,
            Op::Gt => left > right,
        }
    }
}
