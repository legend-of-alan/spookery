//! The walks over a rule, the id and rank its scope gives it, what its verb targets, and the
//! lookups in the list of rules.

use crate::game::ecs;
use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::cost::Cost;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::expr::Expr;
use crate::game::pack_defs::rule::{EffectTemplate, Rule, Rules, Scope, TargetKind};
use crate::game::Save;

impl Rule {
    /// The start cost, then the end cost. `collect_exprs` relies on this order.
    pub(crate) fn costs(&self) -> impl Iterator<Item = &Cost> {
        self.start_cost.iter().chain(&self.end_cost)
    }

    /// Every condition the rule holds: its `if`, then each factor's.
    pub(crate) fn conds(&self) -> impl Iterator<Item = &Cond> {
        let factor_conds = self.factors.iter().flat_map(|factor| &factor.if_);
        self.if_.iter().chain(factor_conds)
    }

    /// Every effect the rule holds, in the order `visit_templates` walks them, with the effects
    /// in its nested attempts' lists.
    pub(crate) fn collect_templates(&self) -> Vec<&EffectTemplate> {
        let mut templates = Vec::new();
        self.visit_templates(|effect| templates.push(effect));
        templates
    }

    pub(crate) fn visit_templates<'a>(&'a self, mut visit: impl FnMut(&'a EffectTemplate)) {
        let lists = [&self.do_, &self.success, &self.partial, &self.miss];
        for effect in lists.into_iter().flatten() {
            effect.visit(&mut visit);
        }
    }

    /// Every number the rule holds: its `let:` numbers first, in the order written, then its
    /// attempt's total, success_at and partial_at, its costs, its conditions' numbers, its
    /// factors' weights, and its effects' amounts, caps, ticks and nested attempts.
    pub(crate) fn collect_exprs(&self) -> Vec<&Expr> {
        let mut exprs: Vec<&Expr> = self.lets.iter().map(|(_, expr)| expr).collect();
        exprs.extend(
            self.attempt
                .iter()
                .flat_map(pack_defs::rule::Attempt::collect_exprs),
        );
        exprs.extend(self.costs().flat_map(Cost::collect_exprs));
        exprs.extend(self.conds().flat_map(Cond::collect_exprs));
        exprs.extend(self.factors.iter().map(|factor| &factor.weight));
        self.visit_templates(|effect| match effect {
            EffectTemplate::Modifier { add, ticks, .. } => exprs.extend([add, ticks]),
            EffectTemplate::Meter { add, set, .. } => exprs.extend(add.iter().chain(set)),
            EffectTemplate::Item { add, max, .. } => exprs.extend([add].into_iter().chain(max)),
            EffectTemplate::Attempt { attempt, .. } => exprs.extend(attempt.collect_exprs()),
            _ => {}
        });
        exprs
    }
}

impl Scope {
    /// Whether the area, cast member or story the rule is on exists.
    pub(crate) fn exists(&self, reader: ecs::Reader<'_, Save>) -> bool {
        let entity_id = match self {
            Scope::Verb | Scope::Item(_) => return true,
            Scope::Area(id) => entity::Id::Area(id.as_str().into()),
            Scope::Cast(id) => entity::Id::Actor(id.as_str().into()),
            Scope::Story(id) => entity::Id::Story(id.as_str().into()),
        };
        reader.contains(&entity_id)
    }

    pub(crate) fn rank(&self) -> u8 {
        match self {
            Scope::Verb => 0,
            Scope::Area(_) => 1,
            Scope::Item(_) => 2,
            Scope::Cast(_) => 3,
            Scope::Story(_) => 4,
        }
    }

    pub(crate) fn build_id(&self, local_id: &str) -> String {
        match self {
            Scope::Verb => format!("verb:{local_id}"),
            Scope::Area(id) => format!("area:{id}/{local_id}"),
            Scope::Item(id) => format!("item:{id}/{local_id}"),
            Scope::Cast(id) => format!("cast:{id}/{local_id}"),
            Scope::Story(id) => format!("story:{id}/{local_id}"),
        }
    }
}

impl pack_defs::rule::Kind {
    /// The kind of thing the rule's verb targets. A habit and a change rule target nothing.
    pub(crate) fn target_kind(&self) -> TargetKind {
        match self {
            Self::Verb { target, .. } => *target,
            Self::Habit | Self::Change(_) => TargetKind::None,
        }
    }
}

impl TargetKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            TargetKind::None => "none",
            TargetKind::Actor => "actor",
            TargetKind::Area => "area",
            TargetKind::Exit => "exit",
            TargetKind::Tile => "tile",
            TargetKind::Item => "item",
        }
    }
}

impl EffectTemplate {
    /// Calls `visit` on this effect, then on every effect in a nested attempt's lists, walking
    /// into the nested attempts they hold.
    pub(crate) fn visit<'a>(&'a self, mut visit: impl FnMut(&'a EffectTemplate)) {
        fn walk<'a>(effect: &'a EffectTemplate, visit: &mut impl FnMut(&'a EffectTemplate)) {
            visit(effect);
            if let EffectTemplate::Attempt {
                success,
                partial,
                miss,
                ..
            } = effect
            {
                for inner in success.iter().chain(partial).chain(miss) {
                    walk(inner, visit);
                }
            }
        }
        walk(self, &mut visit);
    }
}

impl Rules {
    pub(crate) fn new(rules: Vec<Rule>) -> Self {
        Self { rules }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Rule> {
        self.rules.iter()
    }

    pub(crate) fn get(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.id == id)
    }

    pub(crate) fn list_habits(&self, actor_id: &ActorId) -> Vec<&Rule> {
        self.rules
            .iter()
            .filter(|rule| {
                matches!(&rule.scope, Scope::Cast(id) if *actor_id == **id)
                    && matches!(rule.kind, pack_defs::rule::Kind::Habit)
            })
            .collect()
    }

    /// Every rule in the order rules fire: scope rank, then file path, then position in the file.
    pub(crate) fn list_in_order(&self) -> Vec<&Rule> {
        let mut rules: Vec<&Rule> = self.rules.iter().collect();
        rules.sort_by(|left, right| {
            left.scope
                .rank()
                .cmp(&right.scope.rank())
                .then(left.file.cmp(&right.file))
                .then(left.index.cmp(&right.index))
        });
        rules
    }

    pub fn list_ids_in_order(&self) -> Vec<&str> {
        self.list_in_order()
            .into_iter()
            .map(|rule| rule.id.as_str())
            .collect()
    }
}
