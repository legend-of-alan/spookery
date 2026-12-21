//! Exits, admission, and the journeys that follow them.

pub(crate) mod exit;

use exit::Exit;

use crate::game::ecs;
use crate::game::entity::component::{self, PendingAction};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId, PathId, PlaceId};
use crate::game::pack_defs::rule::{EffectTemplate, MoveDestination, Rule};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::{Intent, Source, Target};
use crate::rules::cond;
use crate::rules::context::Context;
use crate::rules::cost;
use crate::rules::effect::{self, Effect};
use crate::rules::gate;
use crate::rules::view::text;
use crate::Reason;
use spookery_protocol::{ExitSummary, ExitView};

/// The exit this rule travels by: the one its first `move via` that is not a teleport
/// names, in a nested attempt too. `None` when the rule does not travel.
pub(crate) fn find_exit<'d>(
    context: &Context<'d, '_>,
    rule: &Rule,
) -> Result<Option<Exit<'d>>, gate::Refusal> {
    let via = (rule.collect_templates().into_iter()).find_map(|effect| match effect {
        EffectTemplate::Move {
            to: MoveDestination::Via(via),
            teleport: false,
        } => Some(via),
        _ => None,
    });
    match via {
        Some(via) => {
            find_exit_via(context, via).map_err(|code| gate::Refusal::new(context.intent, code))
        }
        None => Ok(None),
    }
}

/// The exit `via` names from the actor's place, or `NO_EXIT`. `via: target` is the intent's
/// path target, and `None` when the target is not a path; any other word is a path id.
pub(crate) fn find_exit_via<'d>(
    context: &Context<'d, '_>,
    via: &str,
) -> Result<Option<Exit<'d>>, Reason> {
    let path_id = match (via, &context.intent.target) {
        ("target", Target::Path(path_id)) => path_id.clone(),
        ("target", _) => return Ok(None),
        (path_id, _) => PathId::from(path_id),
    };
    let entity_id = context.intent.actor_id.clone().map(entity::Id::Actor);
    let reader = context.world.reader();
    let position = (entity_id.as_ref()).and_then(|id| reader.get::<component::Position>(id).get());
    let exit = position.and_then(|position| position.get_exit(context.defs, &path_id));
    let exit = exit.filter(|exit| exit.exists(reader));
    exit.map(Some).ok_or(Reason::NoExit)
}

/// Refuse a missing, hidden, locked, or unpaid exit. A clear exit is `Ok`.
pub(crate) fn admit(context: &Context, rule: &Rule) -> Result<(), gate::Refusal> {
    let Some(exit) = find_exit(context, rule)? else {
        return Ok(());
    };
    let (world, intent) = (context.world, context.intent);
    let actor_id = intent
        .actor_id
        .as_ref()
        .ok_or_else(|| gate::Refusal::new(intent, Reason::UnknownId))?;
    if !is_revealed(world, actor_id, exit) {
        return Err(gate::Refusal::new(intent, Reason::NoExit));
    }
    if is_locked(world, exit.path_def) {
        let detail = if exit.path_def.locked_text.is_empty() {
            "The way is locked.".to_string()
        } else {
            exit.path_def.locked_text.clone()
        };
        return Err(gate::Refusal {
            id: intent.id.clone(),
            code: Reason::NoExit,
            detail: Some(detail),
        });
    }
    cost::afford(context, &exit.path_def.cost)
}

fn is_revealed(world: &ecs::World<Save>, actor_id: &ActorId, exit: Exit<'_>) -> bool {
    let Some(flag_id) = &exit.path_def.revealed_by_flag_id else {
        return true;
    };
    let entity_ids = [entity::Id::Actor(actor_id.clone()), entity::Id::World];
    (entity_ids.iter()).any(|id| world.reader().get::<component::Flag>(id).contains(flag_id))
}

/// Locked: the path has an `if` and its `open` flag is not set.
fn is_locked(world: &ecs::World<Save>, path_def: &pack_defs::path::Def) -> bool {
    let open = world
        .reader()
        .get::<component::Flag>(&entity::Id::Path(path_def.id.clone()))
        .contains(exit::OPEN_FLAG_ID);
    path_def.is_conditional() && !open
}

/// Open each locked path whose `if` an actor at an end it leaves from meets, with a flag effect
/// written as no one, under the intent `open:<path>`. Runs at the end of each round, after
/// triggers.
pub(crate) fn open_conditional_paths(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    presence: &Presence,
    effects: &mut Vec<Effect>,
    refusals: &mut Vec<gate::Refusal>,
) {
    let mut opens = Vec::new();
    let path_defs = (world.reader().entity_ids().iter()).filter_map(|id| match id {
        entity::Id::Path(path_id) => defs.paths.get(path_id),
        _ => None,
    });
    for path_def in path_defs.filter(|path_def| is_locked(world, path_def)) {
        let target = Target::Path(path_def.id.clone());
        let mut from_place_ids = (path_def.end_place_ids.iter())
            .filter(|place_id| path_def.get_exit_from(place_id.as_str()).is_some());
        let meets_if = from_place_ids.any(|from_place_id| {
            (world.list_actor_ids_at(from_place_id.as_str()).iter()).any(|actor_id| {
                let (target, if_) = (target.clone(), &path_def.if_);
                cond::eval_if(defs, world, presence, actor_id, "travel", target, if_)
            })
        });
        if !meets_if {
            continue;
        }
        let id = format!("open:{}", path_def.id);
        let intent = Intent::new(id, world.round_index, None, Source::Engine, "open", target);
        let kind = effect::Kind::Flag {
            entity_id: entity::Id::Path(path_def.id.clone()),
            flag_id: exit::OPEN_FLAG_ID.to_string(),
            value: true,
        };
        opens.push((Effect::new(None, &intent.id, kind), intent));
    }
    for (effect, intent) in opens {
        let savepoint = world.build_savepoint();
        match effect.clone().apply(defs, world, presence, &intent) {
            Ok(()) => effects.push(effect),
            Err(reason) => {
                world.rollback(savepoint);
                refusals.push(gate::Refusal::new(&intent, reason));
            }
        }
    }
}

/// The exits of `place_id` this actor is allowed to see. An exit not yet revealed to them stays
/// off the list.
pub(crate) fn list_visible_exits_at(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
    place_id: &str,
) -> Vec<ExitView> {
    exit::list_existing(defs, world.reader(), place_id)
        .filter(|exit| is_revealed(world, actor_id, *exit))
        .map(|exit| build_exit_view(defs, world, actor_id, exit))
        .collect()
}

/// `exit` as `actor_id` sees it now: where it goes, its ticks read for their walk (0 when they
/// cannot be read), and whether it is locked. The ticks are read against a travel intent with no
/// id, with no player in the session, since a number reads no presence.
pub(crate) fn build_exit_view(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
    exit: Exit<'_>,
) -> ExitView {
    let travel_intent = Intent::new(
        String::new(),
        world.round_index,
        Some(actor_id.clone()),
        Source::Player,
        "travel",
        Target::Path(exit.path_def.id.clone()),
    );
    let presence = Presence::default();
    let context = Context::new(defs, world, &presence, &travel_intent);
    let ExitSummary {
        path_id,
        name,
        place_id,
        place_name,
        locked,
    } = build_exit_summary(defs, world, exit);
    ExitView {
        path_id,
        name,
        place_id,
        place_name,
        ticks: cost::read_ticks(&context, &exit.path_def.cost).unwrap_or(0),
        locked,
    }
}

/// Every exit of `place_id` that exists, revealed to anyone or not, for the GM.
pub(crate) fn list_exit_summaries(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    place_id: &str,
) -> Vec<ExitSummary> {
    exit::list_existing(defs, world.reader(), place_id)
        .map(|exit| build_exit_summary(defs, world, exit))
        .collect()
}

/// `exit` as it is now, without its ticks: where it goes and whether it is locked.
fn build_exit_summary(defs: &PackDefs, world: &ecs::World<Save>, exit: Exit<'_>) -> ExitSummary {
    ExitSummary {
        path_id: exit.path_def.id.to_string(),
        name: exit.get_name(defs).to_string(),
        place_id: exit.to_place_id().to_string(),
        place_name: text::get_place_name(defs, exit.to_place_id().as_str()).unwrap_or_default(),
        locked: is_locked(world, exit.path_def),
    }
}

/// Write every actor's visit to the place they are in, with the exits they see, for `map`. Runs
/// once at the end of each round, after triggers, so an exit a flag reveals is seen in the round
/// the flag is set.
pub(crate) fn write_visits(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
) -> Result<(), Reason> {
    let mut visits: Vec<(entity::Id, PlaceId, Vec<String>)> = Vec::new();
    for (entity_id, position) in world.reader().query::<&component::Position>().iter() {
        let entity::Id::Actor(actor_id) = entity_id else {
            continue;
        };
        let position = position
            .get()
            .filter(|position| position.exists(defs, world.reader()));
        if let Some(place_id) = position.and_then(component::Position::place_id) {
            let path_ids = list_visible_path_ids(defs, world, actor_id);
            visits.push((entity_id.clone(), place_id.clone(), path_ids));
        }
    }
    for (entity_id, place_id, path_ids) in visits {
        (world.get_mut::<component::Visit>(&entity_id)).set(place_id.as_str(), path_ids)?;
    }
    Ok(())
}

/// The paths of the exits this actor sees, as their visit to the place keeps them.
pub(crate) fn list_visible_path_ids(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
) -> Vec<String> {
    let exits = list_visible_exits(defs, world, actor_id).into_iter();
    exits.map(|exit| exit.path_id).collect()
}

/// The exits of this actor's place that they are allowed to see.
pub(crate) fn list_visible_exits(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
) -> Vec<ExitView> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    let place_id = world
        .reader()
        .get::<component::Position>(&entity_id)
        .place_id();
    place_id.map_or(Vec::new(), |place_id| {
        list_visible_exits_at(defs, world, actor_id, place_id.as_str())
    })
}

/// Ticks until the rule and its exit end, read for the acting actor. Zero means it
/// ends now. A negative count is `OUT_OF_RANGE`.
pub(crate) fn read_span_ticks(context: &Context, rule: &Rule) -> Result<u64, Reason> {
    let start_cost = rule.start_cost.as_ref();
    let mut ticks = start_cost.map_or(Ok(0), |cost| cost::read_ticks(context, cost))?;
    if let Ok(Some(exit)) = find_exit(context, rule) {
        ticks = ticks.saturating_add(cost::read_ticks(context, &exit.path_def.cost)?);
    }
    Ok(ticks)
}

/// One action whose end tick has been reached. The actor is no longer busy.
pub(crate) struct DueAction {
    pub actor_id: ActorId,
    pub until: u64,
    pub pending: PendingAction,
}

/// Clear every action that ends at or before `until`, earliest first.
pub(crate) fn take_due_actions(
    world: &mut ecs::Writer<'_, Save>,
    until: u64,
) -> Result<Vec<DueAction>, Reason> {
    let mut due_keys: Vec<(u64, ActorId)> = Vec::new();
    for (entity_id, act) in world.reader().query::<&component::Act>().iter() {
        let act = act.get();
        if let (entity::Id::Actor(actor_id), Some(busy_until), Some(_)) =
            (entity_id, act.busy_until, &act.pending)
        {
            if busy_until <= until {
                due_keys.push((busy_until, actor_id.clone()));
            }
        }
    }
    due_keys.sort();
    let mut due_actions = Vec::new();
    for (busy_until, actor_id) in due_keys {
        let entity_id = entity::Id::Actor(actor_id.clone());
        let Some(pending) = world.get_mut::<component::Act>(&entity_id).take_pending()? else {
            continue;
        };
        due_actions.push(DueAction {
            actor_id,
            until: busy_until,
            pending,
        });
    }
    Ok(due_actions)
}
