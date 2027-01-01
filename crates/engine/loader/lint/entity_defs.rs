//! The pack's fixed entities, and the lints on a rule or exit that names an entity the pack does
//! not define, or a meter or item its entity cannot carry.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::game::ecs::Component as _;
use crate::game::entity::component::{FloorItem, Item, Meter};
use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::entity::{self, ActorId, AreaId, StoryId};
use crate::game::pack_defs::expr::Expr;
use crate::game::pack_defs::rule::{EffectTemplate, Rule, Scope};
use crate::loader::lint::list_exits;
use crate::loader::refusal::{FileText, Locator};

/// Each entity a rule's or exit's numbers read that the pack does not define, and each meter they
/// read that its entity does not carry.
pub(in crate::loader) fn find_unknown_meters(
    entity_defs: &EntityDefs,
    rules: &pack_defs::rule::Rules,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in rules.iter() {
        let exprs = rule.collect_exprs();
        let key_path = format!("rules[{}]", rule.index);
        let file_text = FileText::without_text(&rule.file);
        entity_defs.push_unknown_meters(
            &file_text,
            &key_path,
            resolve_fixed_self_id(rule),
            &exprs,
            &mut diagnostics,
        );
    }
    for (file, key_path, exit) in list_exits(entity_defs.areas) {
        let exprs: Vec<&Expr> = exit.if_.iter().flat_map(Cond::collect_exprs).collect();
        let file_text = FileText::without_text(file);
        entity_defs.push_unknown_meters(&file_text, &key_path, None, &exprs, &mut diagnostics);
    }
    diagnostics
}

/// Each entity a rule's or exit's lines name that the pack does not define, once per rule or exit.
/// `find_unknown_meters` reports those its numbers read, at the number's own file location.
pub(in crate::loader) fn find_unknown_entities(
    entity_defs: &EntityDefs,
    rules: &pack_defs::rule::Rules,
) -> Vec<Diagnostic> {
    let rules = (rules.iter()).map(|rule| {
        let rule_or_exit_text = format!("rule '{}'", rule.local_id);
        let key_path = format!("rules[{}]", rule.index);
        (
            rule.file.as_str(),
            rule_or_exit_text,
            key_path,
            rule.collect_mentions(),
        )
    });
    let exits = list_exits(entity_defs.areas).map(|(file, key_path, exit)| {
        let rule_or_exit_text = format!("exit '{}'", exit.id);
        (file, rule_or_exit_text, key_path, exit.collect_mentions())
    });
    let mut diagnostics = Vec::new();
    for (file, rule_or_exit_text, key_path, mentions) in rules.chain(exits) {
        let unknown_ids: BTreeSet<String> = (mentions.entities.iter())
            .filter_map(|object| entity_defs.find_unknown_object_id(object))
            .collect();
        diagnostics.extend(unknown_ids.into_iter().map(|id| {
            let message = format!("{rule_or_exit_text} names '{id}', which is not an entity");
            Diagnostic::schema_error(file, &message, "name an entity the pack defines")
                .at_key_path(&key_path)
        }));
    }
    diagnostics
}

/// Meter effects and conds whose entity is fixed by the pack and does not carry the meter, and item
/// effects on an entity of a kind that cannot carry items. A diagnostic about a factor's cond points
/// at the factor's file location. Any entity may carry any flag, and `find_unknown_entities`
/// reports an entity the pack does not define.
pub(in crate::loader) fn find_missing_components(
    entity_defs: &EntityDefs,
    rules: &pack_defs::rule::Rules,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in rules.iter() {
        let mut mentions = Vec::new();
        let own_conds = rule.if_.iter().map(|cond| (cond, None));
        let factor_conds = (rule.factors.iter())
            .flat_map(|factor| factor.if_.iter().map(|cond| (cond, factor.file_location)));
        for (cond, file_location) in own_conds.chain(factor_conds) {
            cond.visit(|cond| {
                if let Cond::Meter { of, id, .. } = cond {
                    mentions.push((Meter::ID, of, id.as_str(), file_location));
                }
            });
        }
        rule.visit_templates(|effect| match effect {
            EffectTemplate::Meter { of, id, .. } => {
                mentions.push((Meter::ID, of, id.as_str(), None))
            }
            EffectTemplate::Item { of, id, .. } => mentions.push((Item::ID, of, id.as_str(), None)),
            _ => {}
        });
        let fixed_self_id = resolve_fixed_self_id(rule);
        for (component_id, of, id, file_location) in mentions {
            if entity_defs.find_unknown_object_id(of).is_some() {
                continue;
            }
            let reason = match component_id {
                Meter::ID => entity_defs.find_meter_not_carried_reason(fixed_self_id, of, id),
                _ => entity_defs.find_item_not_carried_reason(fixed_self_id, of),
            };
            let Some(reason) = reason else {
                continue;
            };
            diagnostics.push(
                Diagnostic::schema_error(
                    &rule.file,
                    &format!(
                        "rule '{}' names {component_id} '{id}', but {reason}",
                        rule.local_id
                    ),
                    "declare it on that entity, or name an entity that has it",
                )
                .at_key_path(format!("rules[{}]", rule.index))
                .at_file_location(file_location),
            );
        }
    }
    diagnostics
}

/// The actor `self` always is on `rule`: the cast member, on its own habit.
fn resolve_fixed_self_id(rule: &Rule) -> Option<&str> {
    match (&rule.scope, &rule.kind) {
        (Scope::Cast(id), pack_defs::rule::Kind::Habit) => Some(id),
        _ => None,
    }
}

/// The meters each entity carries, and the cast, areas and stories an `of` may name.
pub(in crate::loader) struct EntityDefs<'d> {
    pub meters: &'d BTreeMap<String, pack_defs::meter::Def>,
    pub world_meters: &'d BTreeMap<String, pack_defs::meter::Def>,
    pub cast: &'d BTreeMap<ActorId, pack_defs::cast::Def>,
    pub areas: &'d BTreeMap<AreaId, pack_defs::area::Def>,
    pub stories: &'d BTreeMap<StoryId, pack_defs::story::Def>,
}

impl EntityDefs<'_> {
    /// The one entity `of` names whatever the round: `world`, an area, a story, a cast id,
    /// or `self` on a cast member's own habit. `None` when only play time knows it.
    fn find_fixed_entity_id(
        &self,
        fixed_self_id: Option<&str>,
        of: &pack_defs::grammar::Object,
    ) -> Option<entity::Id> {
        match of {
            pack_defs::grammar::Object::World => Some(entity::Id::World),
            pack_defs::grammar::Object::Area(id) => Some(entity::Id::Area(id.clone())),
            pack_defs::grammar::Object::Story(id) => Some(entity::Id::Story(id.clone())),
            pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Id(id))
                if self.cast.contains_key(id) =>
            {
                Some(entity::Id::Actor(id.clone()))
            }
            pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Self_) => {
                fixed_self_id.map(|id| entity::Id::Actor(id.into()))
            }
            _ => None,
        }
    }

    /// The reason the entity `of` names can never carry items, or `None` when it may.
    fn find_item_not_carried_reason(
        &self,
        fixed_self_id: Option<&str>,
        of: &pack_defs::grammar::Object,
    ) -> Option<String> {
        let entity_id = self.find_fixed_entity_id(fixed_self_id, of)?;
        let kind = entity_id.kind();
        let can_carry_items = Item::KINDS.contains(&kind) || FloorItem::KINDS.contains(&kind);
        (!can_carry_items).then(|| format!("{entity_id} cannot carry items"))
    }

    /// The reason meter `meter_id` of the entity `of` names can never be read or written, or
    /// `None` when it may be.
    /// An entity known only at play time is not guessed: only its meter id is checked.
    fn find_meter_not_carried_reason(
        &self,
        fixed_self_id: Option<&str>,
        of: &pack_defs::grammar::Object,
        meter_id: &str,
    ) -> Option<String> {
        let def = self.meters.get(meter_id);
        match self.find_fixed_entity_id(fixed_self_id, of) {
            Some(entity::Id::World) if self.world_meters.contains_key(meter_id) => None,
            Some(entity::Id::World) => Some(format!("the world carries no meter '{meter_id}'")),
            Some(id) if !def.is_some_and(|def| def.is_on(&id)) => {
                Some(match def.and_then(|def| def.entity_id.as_ref()) {
                    Some(entity_id) => format!("only {entity_id} carries meter '{meter_id}'"),
                    None => format!("{id} carries no meter '{meter_id}'"),
                })
            }
            None if def.is_none() => Some(format!("no file declares meter '{meter_id}'")),
            _ => None,
        }
    }

    /// The id `of` gives when no area, story or cast member has it.
    fn find_unknown_object_id(&self, of: &pack_defs::grammar::Object) -> Option<String> {
        match of {
            pack_defs::grammar::Object::Actor(
                pack_defs::grammar::Actor::Self_ | pack_defs::grammar::Actor::Target,
            )
            | pack_defs::grammar::Object::Here
            | pack_defs::grammar::Object::World => None,
            pack_defs::grammar::Object::Area(id) if self.areas.contains_key(id) => None,
            pack_defs::grammar::Object::Area(id) => Some(format!("area:{id}")),
            pack_defs::grammar::Object::Story(id) if self.stories.contains_key(id) => None,
            pack_defs::grammar::Object::Story(id) => Some(format!("story:{id}")),
            pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Id(id))
                if self.cast.contains_key(id) =>
            {
                None
            }
            pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Id(id)) => {
                Some(id.to_string())
            }
        }
    }

    /// The meter variables in `exprs` whose entity is unknown or does not carry the meter, at
    /// `key_path` in `file_text` and at each variable's file location.
    fn push_unknown_meters(
        &self,
        file_text: &FileText,
        key_path: &str,
        fixed_self_id: Option<&str>,
        exprs: &[&Expr],
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        for expr in exprs {
            for variable in expr.collect_variables() {
                let Expr::Meter {
                    of,
                    id: meter_id,
                    file_location,
                } = variable
                else {
                    continue;
                };
                let at = Locator::FileLocation(*file_location);
                let refuse = |message, hint| file_text.refuse_at(key_path, at, message, hint);
                if let Some(id) = self.find_unknown_object_id(of) {
                    diagnostics.push(refuse(
                        format!("expression names '{id}', which is not an entity"),
                        "use self, target, here, world, area:<id>, story:<id>, or a cast id",
                    ));
                } else if let Some(reason) =
                    self.find_meter_not_carried_reason(fixed_self_id, of, meter_id)
                {
                    diagnostics.push(refuse(
                        format!("expression reads meter '{meter_id}', but {reason}"),
                        "declare the meter on that entity, or read one that exists",
                    ));
                }
            }
        }
    }
}
