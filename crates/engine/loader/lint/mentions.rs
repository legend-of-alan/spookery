//! What a rule's or an exit's lines name.

use std::collections::BTreeSet;

use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::cost::Cost;
use crate::game::pack_defs::entity::{ActorId, PathId, PlaceId};
use crate::game::pack_defs::expr::Expr;
use crate::game::pack_defs::rule::{
    ChangeWatch, EffectTemplate, MoveDestination, Rule, ShowAudience, TargetKind,
};

/// What a rule's or exit's lines name, borrowed from those lines (`'l`) and sorted into entities,
/// item ids and `target` keys. The word `target` stands for whatever the verb targets, so it is
/// kept apart from the entities and items it could name.
#[derive(Default)]
pub(crate) struct Mentions<'l> {
    /// The entities other than `target`, except those that numbers read.
    pub(crate) entities: Vec<pack_defs::grammar::Object>,
    /// The entities other than `target` that numbers read.
    pub(crate) expr_entities: Vec<pack_defs::grammar::Object>,
    /// The item ids other than `target`, each once.
    pub(crate) item_ids: BTreeSet<&'l str>,
    /// Each key that says `target`, as written and in the order written, with what the verb
    /// may target for it to name something. A refusal suggests the first.
    target_keys: Vec<(&'static str, &'static [TargetKind])>,
}

impl<'l> Mentions<'l> {
    /// What `conds` and `costs` name (`subject:`, `place:`, `id:` and `of:` on a cond, then a
    /// cost's `items:`), and in `expr_entities` what `exprs` read. A `target` in a number has the
    /// key `a number`.
    pub(crate) fn of(
        conds: &'l [Cond],
        costs: impl IntoIterator<Item = &'l Cost>,
        exprs: Vec<&Expr>,
    ) -> Self {
        let mut mentions = Mentions::default();
        for cond in conds {
            cond.visit(|cond| match cond {
                Cond::HasItem { subject, id, .. } | Cond::Equipped { subject, id } => {
                    mentions.add_actor("subject:", subject);
                    mentions.add_item_id("id:", id);
                }
                Cond::At { subject, place_id } => {
                    mentions.add_actor("subject:", subject);
                    mentions.add_position(place_id);
                }
                Cond::Meter { of, .. } => mentions.add_entity("of:", of),
                Cond::Flag { of, .. } => mentions.add_flag_entity("of:", of),
                _ => {}
            });
        }
        for (id, _) in costs.into_iter().flat_map(|cost| &cost.items) {
            mentions.add_item_id("a cost's items:", id);
        }
        for variable in exprs.into_iter().flat_map(Expr::collect_variables) {
            match variable {
                Expr::Meter {
                    of: pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Target),
                    ..
                } => mentions.add_target("a number", &[TargetKind::Actor]),
                Expr::Meter { of, .. } => mentions.expr_entities.push(of.clone()),
                _ => {}
            }
        }
        mentions
    }

    fn add_entity(&mut self, key: &'static str, of: &pack_defs::grammar::Object) {
        match of {
            pack_defs::grammar::Object::Actor(actor) => self.add_actor(key, actor),
            of => self.entities.push(of.clone()),
        }
    }

    /// As `add_entity`, but `target` may also be an exit: a flag on its path.
    fn add_flag_entity(&mut self, key: &'static str, of: &pack_defs::grammar::Object) {
        match of {
            pack_defs::grammar::Object::Actor(pack_defs::grammar::Actor::Target) => {
                self.add_target(key, &[TargetKind::Actor, TargetKind::Path]);
            }
            of => self.add_entity(key, of),
        }
    }

    fn add_actor(&mut self, key: &'static str, actor: &pack_defs::grammar::Actor) {
        match actor {
            pack_defs::grammar::Actor::Target => self.add_target(key, &[TargetKind::Actor]),
            actor => self
                .entities
                .push(pack_defs::grammar::Object::Actor(actor.clone())),
        }
    }

    fn add_actor_id(&mut self, id: ActorId) {
        let actor = pack_defs::grammar::Actor::Id(id);
        self.entities.push(pack_defs::grammar::Object::Actor(actor));
    }

    fn add_place_id(&mut self, id: PlaceId) {
        self.entities.push(pack_defs::grammar::Object::Place(id));
    }

    fn add_path_id(&mut self, id: PathId) {
        self.entities.push(pack_defs::grammar::Object::Path(id));
    }

    /// Where an `at` cond or a change watch says an actor is: a place id, or `path:<id>`.
    fn add_position(&mut self, position_text: &str) {
        match position_text.strip_prefix("path:") {
            Some(path_id) => self.add_path_id(path_id.into()),
            None => self.add_place_id(position_text.into()),
        }
    }

    fn add_item_id(&mut self, key: &'static str, id: &'l str) {
        match id {
            "target" => self.add_target(key, &[TargetKind::Item]),
            id => _ = self.item_ids.insert(id),
        }
    }

    fn add_target(&mut self, key: &'static str, allowed: &'static [TargetKind]) {
        self.target_keys.push((key, allowed));
    }

    /// The first of the target keys where a verb that targets `target_kind` does not allow
    /// `target`, as the key and what it needs the verb to target. A habit, a change rule and an
    /// exit target nothing.
    pub(crate) fn find_misplaced_target(
        self,
        target_kind: TargetKind,
    ) -> Option<(&'static str, TargetKind)> {
        let misplaced =
            (self.target_keys.into_iter()).find(|(_, allowed)| !allowed.contains(&target_kind));
        misplaced.map(|(key, allowed)| (key, allowed[0]))
    }
}

impl Rule {
    /// The entities, item ids and `target`s the rule's lines name: its conds', costs' and
    /// numbers', then its arrive or leave watch's, then on its effects `of:`, `subject:`, `to:`,
    /// `place:`, a nested attempt's `by:`, `id:`, `move to:` and `move via:`. A show to `self`,
    /// `here` or every present player names none.
    pub(crate) fn collect_mentions(&self) -> Mentions<'_> {
        let mut mentions = Mentions::of(&self.if_, self.costs(), self.collect_exprs());
        if let pack_defs::rule::Kind::Change(
            ChangeWatch::Arrive { place_id, subject } | ChangeWatch::Leave { place_id, subject },
        ) = &self.kind
        {
            mentions.add_position(place_id);
            if let pack_defs::grammar::Subject::Id(id) = subject {
                mentions.add_actor_id(id.as_str().into());
            }
        }
        self.visit_templates(|effect| {
            match effect {
                EffectTemplate::Meter { of, .. } | EffectTemplate::Item { of, .. } => {
                    mentions.add_entity("of:", of);
                }
                EffectTemplate::Flag { of, .. } => mentions.add_flag_entity("of:", of),
                EffectTemplate::Modifier { to, .. } | EffectTemplate::Memory { to, .. } => {
                    mentions.add_actor("to:", to);
                }
                EffectTemplate::Equip { subject, .. } | EffectTemplate::Unequip { subject, .. } => {
                    mentions.add_actor("subject:", subject);
                }
                EffectTemplate::Attempt { by, .. } => mentions.add_actor("by:", by),
                EffectTemplate::Move { to, .. } => match to {
                    MoveDestination::Target => {
                        mentions.add_target("move to:", &[TargetKind::Place])
                    }
                    MoveDestination::Via(via) if via == "target" => {
                        mentions.add_target("move via:", &[TargetKind::Path]);
                    }
                    MoveDestination::Via(path_id) => {
                        mentions.add_path_id(path_id.as_str().into());
                    }
                    MoveDestination::Place(place_id) => {
                        mentions.add_place_id(place_id.as_str().into());
                    }
                },
                EffectTemplate::Note {
                    to_ids, place_id, ..
                } => {
                    for id in to_ids {
                        mentions.add_actor_id(id.clone());
                    }
                    if let Some(id) = place_id {
                        mentions.add_place_id(id.clone());
                    }
                }
                EffectTemplate::Show {
                    to: ShowAudience::Actors(ids),
                    ..
                } => {
                    for id in ids {
                        mentions.add_actor_id(id.clone());
                    }
                }
                EffectTemplate::Show { .. } => {}
            }
            if let EffectTemplate::Item { id, .. }
            | EffectTemplate::Equip { id, .. }
            | EffectTemplate::Unequip { id, .. } = effect
            {
                mentions.add_item_id("id:", id);
            }
        });
        mentions
    }
}
