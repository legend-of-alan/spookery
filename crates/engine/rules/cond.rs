//! Whether conditions hold, and the comparison they and `crosses:` make.

use crate::game::ecs;
use crate::game::entity::component::{self, Note};
use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::{Intent, Source, Target};
use crate::rules::context::Context;
use crate::rules::expr::eval;
use crate::rules::meter;
use crate::rules::tiles;
use crate::Reason;

/// Every condition holds. A failed `has_item` is [`Reason::MissingItem`].
pub(crate) fn eval_all(context: &Context, conds: &[Cond]) -> Result<(), Reason> {
    match find_unmet(context, conds)? {
        Some(cond) => Err(classify_refusal(cond)),
        None => Ok(()),
    }
}

/// The first of `conds` that does not hold. `Err` when one before it cannot be evaluated.
pub(crate) fn find_unmet<'c>(
    context: &Context,
    conds: &'c [Cond],
) -> Result<Option<&'c Cond>, Reason> {
    for cond in conds {
        if !holds(context, cond)? {
            return Ok(Some(cond));
        }
    }
    Ok(None)
}

/// Whether `conds` hold for `actor_id` doing `verb_id` to `target`. With no actor, conds that
/// need one do not hold. `help`, exit locks and an NPC's habit list read an `if` this way: they
/// have no intent, so they read it against a probe with no id.
pub(crate) fn eval_if(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: Option<&ActorId>,
    verb_id: &str,
    target: Target,
    conds: &[Cond],
) -> bool {
    let probe = Intent::new(
        String::new(),
        world.round_index,
        actor_id.cloned(),
        Source::Player,
        verb_id,
        target,
    );
    eval_all(&Context::new(defs, world, presence, &probe), conds).is_ok()
}

fn classify_refusal(cond: &Cond) -> Reason {
    match cond {
        Cond::HasItem { .. } => Reason::MissingItem,
        _ => Reason::Ineligible,
    }
}

fn holds(context: &Context, cond: &Cond) -> Result<bool, Reason> {
    let world = context.world;
    match cond {
        Cond::HasItem { subject, id, count } => {
            let entity_id = entity::Id::Actor(subject.resolve_actor_id(context)?.clone());
            let item_id = context.resolve_item_id(id)?;
            let items = world.reader().get::<component::Item>(&entity_id);
            Ok(i64::from(items.get(&item_id).copied().unwrap_or(0)) >= eval::eval(context, count)?)
        }
        Cond::Equipped { subject, id } => {
            let entity_id = entity::Id::Actor(subject.resolve_actor_id(context)?.clone());
            let item_id = context.resolve_item_id(id)?;
            let equipment = world.reader().get::<component::Equipment>(&entity_id);
            let is_equipped = equipment
                .iter()
                .any(|(_, equipped_id)| *equipped_id == item_id);
            Ok(is_equipped)
        }
        Cond::Meter { of, id, op, value } => {
            let entity_id = of.resolve_entity_id(context)?;
            let current = meter::read_value(context.defs, world, &entity_id, id)?;
            let bound = eval::eval(context, value)?;
            Ok(op.holds(current, bound))
        }
        Cond::Flag {
            of,
            id: flag_id,
            is,
        } => {
            let entity_id = of.resolve_entity_id(context)?;
            let is_set = (world.reader().get::<component::Flag>(&entity_id)).contains(flag_id);
            Ok(is_set == *is)
        }
        Cond::At { subject, area_id } => {
            let entity_id = entity::Id::Actor(subject.resolve_actor_id(context)?.clone());
            let actor_area_id = world.reader().get::<component::Area>(&entity_id).get();
            Ok(actor_area_id.is_some_and(|actor_area_id| actor_area_id == area_id.as_str()))
        }
        Cond::Cycle { id, from, to } => {
            let cycles = &context.defs.world.cycles;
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
        Cond::NoteExists(id) => Ok(world.reader().get::<Note>(&entity::Id::World).contains(id)),
        Cond::TileTag { of, tag } => {
            let actor_area_id = context.resolve_actor_area_id()?;
            let area_position = tiles::resolve_area_position(context, of)?;
            let Some((area_id, position)) =
                area_position.filter(|(area_id, _)| *area_id == actor_area_id)
            else {
                return Ok(false);
            };
            let tile = tiles::get_grid(context.defs, area_id)?.get(position);
            Ok(tile.is_some_and(|tile| tile.tags.contains(tag)))
        }
        Cond::Within {
            from,
            to,
            max_tiles,
        } => {
            let Some((_, from, to)) = resolve_positions_in_one_area(context, from, to)? else {
                return Ok(false);
            };
            let distance = i64::from(tiles::compute_distance(from, to));
            Ok(distance <= eval::eval(context, max_tiles)?)
        }
        Cond::LineClear { from, to, layer } => {
            let Some((area_id, from, to)) = resolve_positions_in_one_area(context, from, to)?
            else {
                return Ok(false);
            };
            let grid = tiles::get_grid(context.defs, area_id)?;
            Ok(tiles::is_line_clear(grid, from, to, *layer))
        }
        Cond::All(inner) => {
            let mut result = Ok(true);
            for cond in inner {
                match holds(context, cond) {
                    Ok(false) => return Ok(false),
                    Ok(true) => {}
                    Err(Reason::Schema) if context.intent.actor_id.is_none() => {
                        result = Err(Reason::Schema);
                    }
                    Err(reason) => return Err(reason),
                }
            }
            result
        }
        Cond::Any(inner) => {
            let mut result = Ok(false);
            for cond in inner {
                match holds(context, cond) {
                    Ok(true) => return Ok(true),
                    Ok(false) => {}
                    Err(Reason::Schema) if context.intent.actor_id.is_none() => {
                        result = Err(Reason::Schema);
                    }
                    Err(reason) => return Err(reason),
                }
            }
            result
        }
        Cond::Not(inner) => Ok(!holds(context, inner)?),
    }
}

/// The area `from` and `to` are both in and the tile of each, `None` when they share no area.
fn resolve_positions_in_one_area<'a>(
    context: &Context<'_, 'a>,
    from: &'a pack_defs::grammar::Actor,
    to: &'a pack_defs::grammar::Actor,
) -> Result<Option<(&'a AreaId, Position, Position)>, Reason> {
    let from = tiles::resolve_area_position(context, from)?;
    let to = tiles::resolve_area_position(context, to)?;
    let ends = from.zip(to).filter(|(from, to)| from.0 == to.0);
    Ok(ends.map(|((area_id, from), (_, to))| (area_id, from, to)))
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
