//! The pack's fixed entities, and the lints on a rule or path that names an entity the pack does
//! not define, or a meter, flag or item its entity cannot carry.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::game::ecs::Component as _;
use crate::game::entity::component::{Flag, Item, Meter};
use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::entity::{self, ActorId, PlaceId, StoryId};
use crate::game::pack_defs::expr::Expr;
use crate::game::pack_defs::rule::{EffectTemplate, Rule, Scope, TargetKind};
use crate::loader::map;
use crate::loader::refusal::{FileText, Locator};
use crate::rules::travel::exit;

/// Each entity a rule's or path's numbers read that the pack does not define, and each meter they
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
    for (index, path_def) in entity_defs.paths.iter().enumerate() {
        let key_path = format!("paths[{index}]");
        let file_text = FileText::without_text(map::FILE);
        entity_defs.push_unknown_meters(
            &file_text,
            &key_path,
            None,
            &path_def.collect_exprs(),
            &mut diagnostics,
        );
    }
    diagnostics
}

/// Each entity a rule's or path's lines name that the pack does not define, once per rule or path.
/// `find_unknown_meters` reports those its numbers read, at the number's own file location.
pub(in crate::loader) fn find_unknown_entities(
    entity_defs: &EntityDefs,
    rules: &pack_defs::rule::Rules,
) -> Vec<Diagnostic> {
    let rules = (rules.iter()).map(|rule| {
        let rule_or_path = format!("rule '{}'", rule.local_id);
        let key_path = format!("rules[{}]", rule.index);
        (
            rule.file.as_str(),
            rule_or_path,
            key_path,
            rule.collect_mentions(),
        )
    });
    let paths = (entity_defs.paths.iter().enumerate()).map(|(index, path_def)| {
        let rule_or_path = format!("path '{}'", path_def.id);
        let key_path = format!("paths[{index}]");
        (
            map::FILE,
            rule_or_path,
            key_path,
            path_def.collect_mentions(),
        )
    });
    let mut diagnostics = Vec::new();
    for (file, rule_or_path, key_path, mentions) in rules.chain(paths) {
        let unknown_ids: BTreeSet<String> = (mentions.entities.iter())
            .filter_map(|object| entity_defs.find_unknown_object_id(object))
            .collect();
        diagnostics.extend(unknown_ids.into_iter().map(|id| {
            let message = format!("{rule_or_path} names '{id}', which is not an entity");
            Diagnostic::schema_error(file, &message, "name an entity the pack defines")
                .at_key_path(&key_path)
        }));
    }
    diagnostics
}

/// Meter effects and conds whose entity is fixed by the pack and does not carry the meter, and
/// flag effects and conds on a path that cannot carry the flag, and item effects on an entity of a
/// kind that cannot carry items. Any other entity may carry any flag, and `find_unknown_entities`
/// reports an entity the pack does not define.
pub(in crate::loader) fn find_missing_components(
    entity_defs: &EntityDefs,
    rules: &pack_defs::rule::Rules,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in rules.iter() {
        let mut mentions = Vec::new();
        for cond in &rule.if_ {
            cond.visit(|cond| match cond {
                Cond::Meter { of, id, .. } => mentions.push((Meter::ID, of, id.as_str())),
                Cond::Flag { of, id, .. } => mentions.push((Flag::ID, of, id.as_str())),
                _ => {}
            });
        }
        rule.visit_templates(|effect| match effect {
            EffectTemplate::Meter { of, id, .. } => mentions.push((Meter::ID, of, id.as_str())),
            EffectTemplate::Flag { of, id, .. } => mentions.push((Flag::ID, of, id.as_str())),
            EffectTemplate::Item { of, id, .. } => mentions.push((Item::ID, of, id.as_str())),
            _ => {}
        });
        let fixed_self_id = resolve_fixed_self_id(rule);
        let target = rule.kind.target_kind();
        for (component_id, of, id) in mentions {
            if entity_defs.find_unknown_object_id(of).is_some() {
                continue;
            }
            let reason = match component_id {
                Meter::ID => entity_defs.find_meter_not_carried_reason(fixed_self_id, of, id),
                Item::ID => entity_defs.find_item_not_carried_reason(fixed_self_id, of, target),
                _ => entity_defs.find_flag_not_carried_reason(of, id, target),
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
                .at_key_path(format!("rules[{}]", rule.index)),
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

/// The meters each entity carries, and the cast, places, exits and stories an `of` may name.
pub(in crate::loader) struct EntityDefs<'d> {
    pub meters: &'d BTreeMap<String, pack_defs::meter::Def>,
    pub world_meters: &'d BTreeMap<String, pack_defs::meter::Def>,
    pub cast: &'d BTreeMap<ActorId, pack_defs::cast::Def>,
    pub places: &'d BTreeMap<PlaceId, pack_defs::place::Def>,
    pub paths: &'d pack_defs::path::Paths,
    pub stories: &'d BTreeMap<StoryId, pack_defs::story::Def>,
}

impl EntityDefs<'_> {
    /// The one entity `of` names whatever the round: `world`, a place, a path, a story, a cast id,
    /// or `self` on a cast member's own habit. `None` when only play time knows it.
    fn find_fixed_entity_id(
        &self,
        fixed_self_id: Option<&str>,
        of: &pack_defs::grammar::Object,
    ) -> Option<entity::Id> {
        match of {
            pack_defs::grammar::Object::World => Some(entity::Id::World),
            pack_defs::grammar::Object::Place(id) => Some(entity::Id::Place(id.clone())),
            pack_defs::grammar::Object::Story(id) => Some(entity::Id::Story(id.clone())),
            pack_defs::grammar::Object::Path(id) => Some(entity::Id::Path(id.clone())),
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

    /// The reason the entity `of` names can never carry items, or `None` when it may. `target` is
    /// the kind of thing the rule's verb targets, so `of: target` names a path only on a verb that
    /// targets one.
    fn find_item_not_carried_reason(
        &self,
        fixed_self_id: Option<&str>,
        of: &pack_defs::grammar::Object,
        target: TargetKind,
    ) -> Option<String> {
        let target_object = pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Target);
        let (text, kind) = if *of == target_object && target == TargetKind::Path {
            ("target".to_string(), entity::Kind::Path)
        } else {
            let entity_id = self.find_fixed_entity_id(fixed_self_id, of)?;
            (entity_id.to_string(), entity_id.kind())
        };
        (!Item::KINDS.contains(&kind)).then(|| format!("{text} cannot carry items"))
    }

    /// The reason flag `flag_id` of the path `of` names can never be set or tested, or `None`
    /// when it may be or `of` names no path. `target` is the kind of thing the rule's verb
    /// targets, so `of: target` names a path only on a verb that targets one.
    pub(super) fn find_flag_not_carried_reason(
        &self,
        of: &pack_defs::grammar::Object,
        flag_id: &str,
        target: TargetKind,
    ) -> Option<String> {
        let path_def = match of {
            pack_defs::grammar::Object::Path(id) => self.paths.get(id),
            pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Target)
                if target == TargetKind::Path =>
            {
                None
            }
            _ => return None,
        };
        if flag_id != exit::OPEN_FLAG_ID {
            return Some(format!(
                "a path carries only the flag '{}'",
                exit::OPEN_FLAG_ID
            ));
        }
        let always_open_path = path_def.filter(|path_def| !path_def.is_conditional());
        always_open_path
            .map(|path_def| format!("path:{} has no if, so it is always open", path_def.id))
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
        if let pack_defs::grammar::Object::Path(id) = of {
            return Some(format!("path:{id} carries no meter '{meter_id}'"));
        }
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

    /// The id `of` gives when no place, path, story or cast member has it.
    fn find_unknown_object_id(&self, of: &pack_defs::grammar::Object) -> Option<String> {
        match of {
            pack_defs::grammar::Object::Actor(
                pack_defs::grammar::Actor::Self_ | pack_defs::grammar::Actor::Target,
            )
            | pack_defs::grammar::Object::Here
            | pack_defs::grammar::Object::World => None,
            pack_defs::grammar::Object::Place(id) if self.places.contains_key(id) => None,
            pack_defs::grammar::Object::Place(id) => Some(format!("place:{id}")),
            pack_defs::grammar::Object::Story(id) if self.stories.contains_key(id) => None,
            pack_defs::grammar::Object::Story(id) => Some(format!("story:{id}")),
            pack_defs::grammar::Object::Path(id) if self.paths.get(id).is_some() => None,
            pack_defs::grammar::Object::Path(id) => Some(format!("path:{id}")),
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
                        "use self, target, here, world, place:<id>, story:<id>, or a cast id",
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
