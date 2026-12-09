//! The place name, place prose and busy line a view carries, and a player's help and map.

use spookery_protocol::{CommandView, PlaceView, Role, COMMANDS};

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::rule::{Scope, TargetKind};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::Target;
use crate::rules::cond;
use crate::rules::gate;
use crate::rules::travel;
use crate::rules::travel::exit;
use crate::Reason;

/// `help`: the built-in player commands but `claim`, then each pack verb `find_verb_rule` reaches
/// now and whose `if` holds. A cast member's or item's verb is reached by naming them
/// (`list_ids`), so it carries that entity as its one name. Each name is the one the
/// player reads. Cost is not checked.
pub(crate) fn build_help(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: &ActorId,
) -> Result<Vec<CommandView>, Reason> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    if !world.reader().contains(&entity_id) {
        return Err(Reason::UnknownId);
    }
    let mut commands: Vec<CommandView> = COMMANDS
        .iter()
        .filter(|command| command.role == Role::Pc && command.id != "claim")
        .map(|command| CommandView {
            id: command.id.to_string(),
            target: TargetKind::None.as_str().to_string(),
            names: Vec::new(),
            scope_id: None,
        })
        .collect();
    let ids = gate::list_ids(defs, world, presence, actor_id);
    let find_name = |id: &String| match ids.iter().find(|named_id| named_id.id == *id) {
        Some(named_id) => Ok(named_id.name.clone()),
        None => get_place_name(defs, id).ok_or(Reason::UnknownId),
    };
    let rule_target_ids: Vec<Option<&str>> = std::iter::once(None)
        .chain(ids.iter().map(|named_id| Some(named_id.id.as_str())))
        .collect();
    for verb_id in defs.list_verb_ids() {
        for &target_id in &rule_target_ids {
            let Some(rule) = gate::find_verb_rule(defs, world, actor_id, &verb_id, target_id)
            else {
                continue;
            };
            let (scope_id, target) = match (&rule.scope, target_id) {
                (_, None) => (None, Target::Empty),
                (Scope::Cast(id), Some(target_id)) if id == target_id => {
                    (Some(id), Target::Actor(id.clone().into()))
                }
                (Scope::Item(id), Some(target_id)) if id == target_id => {
                    (Some(id), Target::Item(id.clone()))
                }
                _ => continue,
            };
            if !cond::eval_if(defs, world, presence, actor_id, &verb_id, target, &rule.if_) {
                continue;
            }
            let kind = rule.kind.target_kind();
            let target_ids = match scope_id {
                Some(scope_id) => vec![scope_id.clone()],
                None => list_target_ids(defs, world, actor_id, kind, &ids),
            };
            let command = CommandView {
                id: verb_id.clone(),
                target: kind.as_str().to_string(),
                names: target_ids.iter().map(find_name).collect::<Result<_, _>>()?,
                scope_id: scope_id.cloned(),
            };
            if !commands.contains(&command) {
                commands.push(command);
            }
        }
    }
    Ok(commands)
}

/// The ids the actor can name now for a command that takes `kind`: the exits from here, the
/// actors or items among `ids`, or the places they visited.
fn list_target_ids(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
    kind: TargetKind,
    ids: &[gate::NamedId],
) -> Vec<String> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    let picked: Vec<String> = match kind {
        TargetKind::None => Vec::new(),
        TargetKind::Path => world
            .reader()
            .get::<component::Position>(&entity_id)
            .place_id()
            .map(|place_id| travel::list_visible_exits_at(defs, world, actor_id, place_id.as_str()))
            .unwrap_or_default()
            .into_iter()
            .map(|exit| exit.path_id)
            .collect(),
        TargetKind::Actor => ids
            .iter()
            .filter(|named_id| {
                (world.reader()).contains(&entity::Id::Actor(named_id.id.as_str().into()))
            })
            .map(|named_id| named_id.id.clone())
            .collect(),
        TargetKind::Item => ids
            .iter()
            .filter(|named_id| defs.items.contains_key(&named_id.id))
            .map(|named_id| named_id.id.clone())
            .collect(),
        TargetKind::Place => list_existing_visits(world.reader().get(&entity_id))
            .map(|(place_id, _)| place_id.to_string())
            .collect(),
    };
    let mut unique = Vec::new();
    for id in picked {
        if !unique.contains(&id) {
            unique.push(id);
        }
    }
    unique
}

/// Each visit in `visits` whose place still exists: the place's id, with the paths seen there.
fn list_existing_visits<'w, 'id>(
    visits: ecs::Ref<'w, 'id, component::Visit>,
) -> impl Iterator<Item = (&'w str, &'w Vec<String>)> + use<'w, 'id> {
    let reader = visits.reader;
    (visits.iter()).filter(move |(id, _)| reader.contains(&entity::Id::Place((*id).into())))
}

/// `map`: each existing place in the actor's `visits` that `is_kept` keeps by id, with the exits
/// they saw there last. Where an exit goes, its ticks and whether it is locked are read now.
pub(crate) fn build_map(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
    is_kept: impl Fn(&str) -> bool,
) -> Result<Vec<PlaceView>, Reason> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    if !world.reader().contains(&entity_id) {
        return Err(Reason::UnknownId);
    }
    let visits = world.reader().get::<component::Visit>(&entity_id);
    let kept_visits = list_existing_visits(visits).filter(|(place_id, _)| is_kept(place_id));
    let places = kept_visits.map(|(place_id, seen_path_ids)| {
        Ok(PlaceView {
            place_id: place_id.to_string(),
            name: get_place_name(defs, place_id).ok_or(Reason::UnknownId)?,
            exits: exit::list_existing(defs, world.reader(), place_id)
                .filter(|exit| {
                    seen_path_ids
                        .iter()
                        .any(|path_id| exit.path_def.id == **path_id)
                })
                .map(|exit| travel::build_exit_view(defs, world, actor_id, exit))
                .collect(),
        })
    });
    places.collect()
}

/// What keeps this actor busy, and until when: `on the stairs until tick 1300` on a walk,
/// `chanting until tick 1300` on any other timed action, read from its verb, and
/// `recovering until tick 1300` in a cooldown.
pub(crate) fn build_busy(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
) -> Option<String> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    let act = world.reader().get::<component::Act>(&entity_id);
    let act_state = act.get();
    let position = world
        .reader()
        .get::<component::Position>(&entity_id)
        .get()?;
    if !act.is_busy(world.world_time) {
        return None;
    }
    let until = act_state.busy_until?;
    let doing = match (&act_state.pending, position.get_walked_exit(defs)) {
        (Some(_), Some(exit)) => format!("on the {}", exit.get_name(defs)),
        (Some(pending), None) => build_gerund(&pending.verb_id),
        (None, _) => "recovering".to_string(),
    };
    Some(format!("{doing} until tick {until}"))
}

/// `chant` as `chanting`, `strike` as `striking`, and `tie` as `tying`.
fn build_gerund(verb: &str) -> String {
    if let Some(stem) = verb.strip_suffix("ie") {
        return format!("{stem}ying");
    }
    match verb.strip_suffix('e') {
        Some(stem) if !stem.is_empty() && !stem.ends_with('e') => format!("{stem}ing"),
        _ => format!("{verb}ing"),
    }
}

/// The description of this actor's current place, from its place prose.
pub(crate) fn build_description(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
) -> String {
    let entity_id = entity::Id::Actor(actor_id.clone());
    let place_id = world
        .reader()
        .get::<component::Position>(&entity_id)
        .place_id();
    let Some(def) = place_id.and_then(|place_id| defs.places.get(place_id)) else {
        return String::new();
    };
    def.body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The name a player reads for the place `id`, or `None` when the pack has no such place.
pub(crate) fn get_place_name(defs: &PackDefs, id: &str) -> Option<String> {
    defs.places.get(id).map(|place| place.name.clone())
}
