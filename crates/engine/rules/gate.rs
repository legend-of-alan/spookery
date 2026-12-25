//! Pick the rule a verb runs, then admit it or refuse it with a reason.

use serde::{Deserialize, Serialize};
use spookery_protocol::{is_named, ItemStack};

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::item::EquipmentSlot;
use crate::game::pack_defs::rule::{Rule, Scope, TargetKind};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::{Intent, Source, Target};
use crate::rules::cond;
use crate::rules::context::Context;
use crate::rules::cost;
use crate::rules::view;
use crate::Reason;

/// One refused intent: its id, its code, and a detail when there is one. Returned from the
/// gate or a stage to the host, which turns it into a `protocol::Refusal`, and stored as
/// written on the round line's `refused`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refusal {
    pub id: String,
    pub code: Reason,
    /// The cost shortfall, or the sentence a locked exit shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Refusal {
    /// `intent` refused with `code` and no detail.
    pub(crate) fn new(intent: &Intent, code: Reason) -> Self {
        Self {
            id: intent.id.clone(),
            code,
            detail: None,
        }
    }
}

/// The rule `actor_id`'s `verb_id` runs, the queue's and the round's alike. An NPC's habit is
/// picked by its local id first; any other verb is `find_verb_rule`'s, looking in `target_id`
/// first.
/// A full rule id picks nothing. A player's verb never runs a habit, and a missing rule is
/// `NOT_IN_SPEC` for it and `UNKNOWN_VERB` for anyone else.
pub(crate) fn pick<'d>(
    defs: &'d PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
    source: Source,
    verb_id: &str,
    target_id: Option<&str>,
) -> Result<&'d Rule, Reason> {
    let found = find_verb_rule(defs, world, actor_id, verb_id, target_id);
    let entity_id = entity::Id::Actor(actor_id.clone());
    let is_pc = world
        .reader()
        .get::<component::ControlType>(&entity_id)
        .is_pc();
    if source == Source::Player && is_pc {
        return found.ok_or(Reason::NotInSpec);
    }
    let habits = defs.rules.list_habits(actor_id);
    let habit = habits.into_iter().find(|rule| rule.local_id == verb_id);
    habit.or(found).ok_or(Reason::UnknownVerb)
}

/// The entity an intent's target names for `pick` to look in first: an actor or an item.
pub(crate) fn read_actor_or_item_id(target: &Target) -> Option<&str> {
    match target {
        Target::Actor(id) => Some(id.as_str()),
        Target::Item(token) => Some(token),
        _ => None,
    }
}

/// The rule of the actor's equipment, in slot order, then the rule of the item or
/// cast member `target_id` names, then the place's own, then the shared verb. Only `when: verb`
/// rules are read, never a habit. A cast member's rule is reached only by naming them, and the gate
/// takes it only while they are in sight (`can_name`). A place's rule is picked only there, so its
/// `here` is that place.
pub(crate) fn find_verb_rule<'d>(
    defs: &'d PackDefs,
    world: &ecs::World<Save>,
    actor_id: &ActorId,
    verb_id: &str,
    target_id: Option<&str>,
) -> Option<&'d Rule> {
    let entity_id = entity::Id::Actor(actor_id.clone());
    let reader = world.reader();
    let equipment = reader.get::<component::Equipment>(&entity_id);
    let equipment_scopes = (EquipmentSlot::ALL.into_iter())
        .filter_map(|slot| equipment.get(slot.as_str()))
        .map(|item_id| Scope::Item(item_id.clone()));
    let target_id = target_id.filter(|id| !id.is_empty());
    let place_id = reader.get::<component::Position>(&entity_id).place_id();
    let scopes = [
        target_id.map(|id| Scope::Item(id.to_string())),
        target_id.map(|id| Scope::Cast(id.to_string())),
        place_id.map(|id| Scope::Place(id.to_string())),
        Some(Scope::Verb),
    ];
    (equipment_scopes.chain(scopes.into_iter().flatten()))
        .find_map(|scope| find_scope_verb_rule(defs, reader, &scope, verb_id))
}

fn find_scope_verb_rule<'d>(
    defs: &'d PackDefs,
    reader: ecs::Reader<'_, Save>,
    scope: &Scope,
    verb_id: &str,
) -> Option<&'d Rule> {
    defs.rules.iter().find(|rule| {
        &rule.scope == scope
            && rule.scope.exists(reader)
            && matches!(
                &rule.kind,
                pack_defs::rule::Kind::Verb { verb_id: id, .. } if id == verb_id
            )
    })
}

/// The rule the intent's verb picks, for its actor and target.
pub(crate) fn pick_rule<'d>(context: &Context<'d, '_>) -> Result<&'d Rule, Refusal> {
    let intent = context.intent;
    let (verb_id, target_id) = (&intent.verb_id, read_actor_or_item_id(&intent.target));
    let actor_id = intent
        .actor_id
        .as_ref()
        .ok_or_else(|| Refusal::new(intent, Reason::UnknownId))?;
    let picked = pick(
        context.defs,
        context.world,
        actor_id,
        intent.source,
        verb_id,
        target_id,
    );
    picked.map_err(|code| Refusal::new(intent, code))
}

/// Check a rule already picked, whoever queued it. A habit whose start counts as an act is
/// `INELIGIBLE` once its NPC has acted this round, and any rule is `BUSY` while its actor is.
/// A verb's target is one the actor may name, read from `ids` when the caller listed
/// it already. The `if` and the start cost are checked for every rule.
pub(crate) fn admit(
    context: &Context,
    rule: &Rule,
    ids: Option<&[NamedId]>,
) -> Result<(), Refusal> {
    let (world, intent) = (context.world, context.intent);
    if let Some(id) = intent.actor_id.as_ref() {
        let entity_id = entity::Id::Actor(id.clone());
        let act = world.reader().get::<component::Act>(&entity_id);
        let acted = act.get().last_act_round == intent.round_index;
        if acted && rule.start_counts_as_act && matches!(rule.kind, pack_defs::rule::Kind::Habit) {
            return Err(Refusal::new(intent, Reason::Ineligible));
        }
        if act.is_busy(world.world_time) {
            return Err(Refusal::new(intent, Reason::Busy));
        }
    }
    crate::rules::travel::admit(context, rule)?;
    if let pack_defs::rule::Kind::Verb { target, .. } = &rule.kind {
        if !can_name(context, ids) {
            return Err(Refusal::new(intent, Reason::NotInSpec));
        }
        let shaped = match target {
            TargetKind::None => matches!(intent.target, Target::Empty),
            TargetKind::Place => matches!(intent.target, Target::Place(_)),
            TargetKind::Path => matches!(intent.target, Target::Path(_)),
            TargetKind::Actor => matches!(intent.target, Target::Actor(_)),
            TargetKind::Item => matches!(intent.target, Target::Item(_)),
        };
        if !shaped {
            return Err(Refusal::new(intent, Reason::Schema));
        }
    }
    cond::eval_all(context, &rule.if_).map_err(|code| Refusal::new(intent, code))?;
    if let Some(cost) = &rule.start_cost {
        cost::afford(context, cost)?;
    }
    Ok(())
}

/// The player command that drops the actor's own action under way.
pub(crate) const CANCEL: &str = "cancel";

/// Whether this intent is a player's `cancel`.
pub(crate) fn is_cancel(intent: &Intent) -> bool {
    intent.source == Source::Player && intent.verb_id == CANCEL
}

/// A player may cancel only their own action under way, off any exit, whose rule is
/// `cancellable`. Anything else is `INELIGIBLE`.
pub(crate) fn admit_cancel(context: &Context) -> Result<(), Refusal> {
    let intent = context.intent;
    let reader = context.world.reader();
    let entity_id = intent.actor_id.clone().map(entity::Id::Actor);
    let pending =
        (entity_id.as_ref()).and_then(|id| reader.get::<component::Act>(id).get().pending.as_ref());
    let walking = (entity_id.as_ref())
        .and_then(|id| reader.get::<component::Position>(id).get())
        .is_some_and(component::Position::is_walking);
    let rule = pending.and_then(|pending| context.defs.rules.get(&pending.rule_id));
    if walking || !rule.is_some_and(|rule| rule.cancellable) {
        return Err(Refusal::new(intent, Reason::Ineligible));
    }
    Ok(())
}

/// A player names only what their actor holds or what `look` shows them: one of `ids`,
/// listed here when the caller has not.
fn can_name(context: &Context, ids: Option<&[NamedId]>) -> bool {
    let intent = context.intent;
    let Some(id) = intent.target.token() else {
        return true;
    };
    let Some(actor_id) = &intent.actor_id else {
        return false;
    };
    let listed;
    let ids = match ids {
        Some(ids) => ids,
        None => {
            listed = list_ids(context.defs, context.world, context.presence, actor_id);
            &listed
        }
    };
    ids.iter().any(|named_id| named_id.id == id)
}

/// An id a player may name, with the names a player reads and types for it.
pub(crate) struct NamedId {
    pub(crate) id: String,
    /// The name the player reads for it.
    pub(crate) name: String,
    /// The other words it answers to when typed: where an exit goes, by place id and name.
    pub(crate) aliases: Vec<String>,
}

impl NamedId {
    pub(crate) fn new(id: &str, name: String) -> Self {
        let id = id.to_string();
        Self {
            id,
            name,
            aliases: Vec::new(),
        }
    }
}

/// Everything a player may name: the items their actor holds, then the place, other actors,
/// items and exits `look` shows them, each with the name that view gives it. A player never
/// names its own actor.
pub(crate) fn list_ids(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    presence: &Presence,
    actor_id: &ActorId,
) -> Vec<NamedId> {
    let Ok(view) = view::build(defs, world, presence, actor_id) else {
        return Vec::new();
    };
    let name_item = |item: ItemStack| NamedId::new(&item.id, item.name);
    let mut ids: Vec<NamedId> = view.items_carried.into_iter().map(name_item).collect();
    ids.push(NamedId::new(&view.place.place_id, view.place.name));
    let actors = view.visible_actor_ids.iter().zip(view.actor_names);
    let others = actors.filter(|(id, _)| *id != actor_id);
    ids.extend(others.map(|(id, name)| NamedId::new(id.as_str(), name)));
    ids.extend(view.items.into_iter().map(name_item));
    ids.extend(view.place.exits.into_iter().map(|exit| NamedId {
        id: exit.path_id,
        name: exit.name,
        aliases: vec![exit.place_id, exit.place_name],
    }));
    ids
}

/// The id `text` names among `ids`, by the id or any name, ignoring case and outer
/// spaces. `None` when nothing has that name. When two or more ids have it, the `Err` is the
/// detail of the `AMBIGUOUS_NAME` refusal: the text and those ids, `Briar: bram, briar`.
pub(crate) fn resolve_id<'a>(ids: &'a [NamedId], text: &str) -> Result<Option<&'a str>, String> {
    let has_name = |named_id: &NamedId| {
        let mut candidates = [&named_id.id, &named_id.name]
            .into_iter()
            .chain(&named_id.aliases);
        candidates.any(|candidate| is_named(text, candidate))
    };
    let mut matches: Vec<&str> = (ids.iter().filter(|named_id| has_name(named_id)))
        .map(|named_id| named_id.id.as_str())
        .collect();
    matches.sort_unstable();
    matches.dedup();
    match matches[..] {
        [] => Ok(None),
        [id] => Ok(Some(id)),
        _ => Err(format!("{}: {}", text.trim(), matches.join(", "))),
    }
}
