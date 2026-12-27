//! Exits, whether an actor may move as a rule says, where the move lands, and the visits `map`
//! reads.

use crate::game::ecs;
use crate::game::entity::component::{self, Transform};
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::exit;
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::rule::{EffectTemplate, MoveTemplate, Rule, TeleportDestination};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::Target;
use crate::rules::cond;
use crate::rules::context::Context;
use crate::rules::gate;
use crate::rules::spatial;
use crate::Reason;
use spookery_protocol::ExitView;

/// Refuse `rule` when the actor cannot make its move now. The move checked is the first one through
/// an exit, or else the first of any sort, nested attempts included. It is refused when its exit is
/// missing, hidden, locked or on another tile, when the actor cannot step onto its tile, or when
/// nobody can stand on its target tile.
pub(crate) fn admit(context: &Context, rule: &Rule) -> Result<(), gate::Refusal> {
    let intent = context.intent;
    let refuse = |code| gate::Refusal::new(intent, code);
    let templates = rule.collect_templates().into_iter();
    let move_templates = templates.filter_map(|effect| match effect {
        EffectTemplate::Move(template) => Some(template),
        _ => None,
    });
    let move_template =
        move_templates.min_by_key(|template| !matches!(template, MoveTemplate::Exit));
    match (move_template, &intent.target) {
        (Some(MoveTemplate::Exit), Target::Exit(_)) => admit_exit(context),
        (Some(MoveTemplate::Step), Target::Tile(position)) => {
            let actor_id = intent.actor_id.as_ref();
            let actor_id = actor_id.ok_or_else(|| refuse(Reason::UnknownId))?;
            let step = spatial::check_step(context, actor_id, *position);
            step.map(|_| ()).map_err(refuse)
        }
        (
            Some(MoveTemplate::Teleport {
                to: TeleportDestination::Target,
                ..
            }),
            Target::Tile(position),
        ) => check_teleport_position(context, *position).map_err(refuse),
        _ => Ok(()),
    }
}

fn admit_exit(context: &Context) -> Result<(), gate::Refusal> {
    let (world, intent) = (context.world, context.intent);
    let refuse = |code| gate::Refusal::new(intent, code);
    let actor_id = intent.actor_id.as_ref();
    let actor_id = actor_id.ok_or_else(|| refuse(Reason::UnknownId))?;
    let exit = find_target_exit(context).map_err(refuse)?;
    if !is_revealed(world, actor_id, exit) {
        return Err(refuse(Reason::NoExit));
    }
    if is_locked(context.defs, world, context.presence, Some(actor_id), exit) {
        let detail = if exit.locked_text.is_empty() {
            "The way is locked.".to_string()
        } else {
            exit.locked_text.clone()
        };
        return Err(gate::Refusal {
            detail: Some(detail),
            ..refuse(Reason::NoExit)
        });
    }
    if !is_at_exit(world, actor_id, exit) {
        let [x, y] = exit.position;
        return Err(gate::Refusal {
            detail: Some(format!("{x},{y}")),
            ..refuse(Reason::NotAtExit)
        });
    }
    Ok(())
}

/// Whether `actor_id` stands on the exit's tile.
fn is_at_exit(world: &ecs::World<Save>, actor_id: &ActorId, exit: &exit::Def) -> bool {
    let area_position = spatial::get_area_position(world, actor_id);
    area_position.is_some_and(|(_, position)| position == exit.position)
}

/// The exit of the actor's area that the intent's target names, or `NO_EXIT`.
fn find_target_exit<'d>(context: &Context<'d, '_>) -> Result<&'d exit::Def, Reason> {
    let Target::Exit(exit_id) = &context.intent.target else {
        return Err(Reason::Schema);
    };
    let area = (context.defs.areas).get(context.resolve_actor_area_id()?);
    let exit = area.and_then(|area| area.find_exit(exit_id));
    exit.filter(|exit| leads_to_existing_area(context.world, exit))
        .ok_or(Reason::NoExit)
}

/// Whether a teleport within the actor's area may land at `position`: a tile an actor can stand on.
fn check_teleport_position(context: &Context, position: Position) -> Result<(), Reason> {
    let area_id = context.resolve_actor_area_id()?;
    spatial::check_walkable(spatial::get_grid(context.defs, area_id)?, position)
}

/// The area `template` takes `actor_id` to, and where they stand and face there. When someone
/// else stands on the tile it names, they land on the nearest open one.
pub(crate) fn find_destination(
    context: &Context,
    actor_id: &ActorId,
    template: &MoveTemplate,
) -> Result<(AreaId, Transform), Reason> {
    let (defs, world) = (context.defs, context.world);
    let entity_id = entity::Id::Actor(actor_id.clone());
    let transform = world.reader().get::<Transform>(&entity_id).get();
    let rotation = transform.ok_or(Reason::UnknownId)?.rotation;
    let (area_id, near_position, rotation) = match template {
        MoveTemplate::Exit => {
            let exit = find_target_exit(context)?;
            if !is_at_exit(world, actor_id, exit) {
                return Err(Reason::NotAtExit);
            }
            let rotation = exit.to_rotation.unwrap_or(rotation);
            (&exit.to_area_id, Some(exit.to_position), rotation)
        }
        MoveTemplate::Step => {
            let Target::Tile(position) = context.intent.target else {
                return Err(Reason::Schema);
            };
            let rotation = spatial::check_step(context, actor_id, position)?;
            let area_id = context.resolve_actor_area_id()?.clone();
            return Ok((area_id, Transform { position, rotation }));
        }
        MoveTemplate::Teleport {
            to,
            rotation: template_rotation,
        } => {
            let (area_id, near_position) = match (to, &context.intent.target) {
                (TeleportDestination::Area(area_id, position), _) => {
                    let area = defs.areas.get(area_id).ok_or(Reason::NoExit)?;
                    (area_id, position.or(area.entry_position))
                }
                (TeleportDestination::Here(position), _)
                | (TeleportDestination::Target, Target::Tile(position)) => {
                    check_teleport_position(context, *position)?;
                    (context.resolve_actor_area_id()?, Some(*position))
                }
                (TeleportDestination::Target, _) => return Err(Reason::Schema),
            };
            (
                area_id,
                near_position,
                template_rotation.unwrap_or(rotation),
            )
        }
    };
    let position = spatial::find_open_position(defs, world, actor_id, area_id, near_position)?;
    Ok((area_id.clone(), Transform { position, rotation }))
}

/// Whether the area the exit goes to exists.
fn leads_to_existing_area(world: &ecs::World<Save>, exit: &exit::Def) -> bool {
    (world.reader()).contains(&entity::Id::Area(exit.to_area_id.clone()))
}

fn is_revealed(world: &ecs::World<Save>, actor_id: &ActorId, exit: &exit::Def) -> bool {
    let Some(flag_id) = &exit.revealed_by_flag_id else {
        return true;
    };
    let entity_ids = [entity::Id::Actor(actor_id.clone()), entity::Id::World];
    (entity_ids.iter()).any(|id| world.reader().get::<component::Flag>(id).contains(flag_id))
}

/// Whether the exit's `if` fails now for `actor_id`, or for the GM, who is no actor, when `None`.
fn is_locked(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: Option<&ActorId>,
    exit: &exit::Def,
) -> bool {
    let target = Target::Exit(exit.id.clone());
    !cond::eval_if(defs, world, presence, actor_id, "travel", target, &exit.if_)
}

/// The exits of `area_id` that go to an area that exists, in file order.
pub(crate) fn list_existing_exits<'d, 'w>(
    defs: &'d PackDefs,
    world: &'w ecs::World<Save>,
    area_id: &str,
) -> impl Iterator<Item = &'d exit::Def> + use<'d, 'w> {
    let exits = (defs.areas.get(area_id).into_iter()).flat_map(|area| &area.exits);
    exits.filter(|exit| leads_to_existing_area(world, exit))
}

/// `exit` as it is now for `actor_id`, or for the GM when `None`.
pub(crate) fn build_exit_view(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: Option<&ActorId>,
    exit: &exit::Def,
) -> ExitView {
    let to_area = defs.areas.get(&exit.to_area_id);
    let area_name = to_area.map_or(String::new(), |area| area.name.clone());
    ExitView {
        id: exit.id.clone(),
        name: exit.name.clone().unwrap_or_else(|| area_name.clone()),
        tile: exit.position,
        area_id: exit.to_area_id.to_string(),
        area_name,
        locked: is_locked(defs, world, presence, actor_id, exit),
    }
}

/// The exits of `area_id` this actor is allowed to see. An exit not yet revealed to them stays
/// off the list.
pub(crate) fn list_visible_exits(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: &ActorId,
    area_id: &AreaId,
) -> Vec<ExitView> {
    list_existing_exits(defs, world, area_id.as_str())
        .filter(|exit| is_revealed(world, actor_id, exit))
        .map(|exit| build_exit_view(defs, world, presence, Some(actor_id), exit))
        .collect()
}

/// Write every actor's visit to the area they are in, with the exits they see, for `map`. Runs
/// once at the end of each round, after triggers, so an exit a flag reveals is seen in the round
/// the flag is set.
pub(crate) fn write_visits(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
) -> Result<(), Reason> {
    let actor_area_ids = world.list_actor_area_ids();
    let actor_area_ids: Vec<_> = actor_area_ids
        .map(|(id, area_id)| (id.clone(), area_id.clone()))
        .collect();
    for (actor_id, area_id) in actor_area_ids {
        write_visit(defs, world, &actor_id, &area_id)?;
    }
    Ok(())
}

/// Write `actor_id`'s visit to `area_id`, with the exits they see there.
pub(crate) fn write_visit(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    actor_id: &ActorId,
    area_id: &AreaId,
) -> Result<(), Reason> {
    let exits = list_existing_exits(defs, world, area_id.as_str());
    let visible_exits = exits.filter(|exit| is_revealed(world, actor_id, exit));
    let exit_ids = visible_exits.map(|exit| exit.id.clone()).collect();
    let entity_id = entity::Id::Actor(actor_id.clone());
    (world.get_mut::<component::Visit>(&entity_id)).set(area_id.as_str(), exit_ids)
}
