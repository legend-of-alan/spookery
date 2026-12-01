//! A rule: what it is attached to, what fires it, its attempt and its effects, and the list of
//! rules.

use crate::pack_defs::cond::{self, Cond};
use crate::pack_defs::cost::Cost;
use crate::pack_defs::entity::{ActorId, PlaceId};
use crate::pack_defs::expr::Expr;
use crate::pack_defs::grammar;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Rule {
    pub id: String,
    pub local_id: String,
    pub scope: Scope,
    pub kind: Kind,
    pub if_: Vec<Cond>,
    /// `let:`: each id and the number it stores, in the order written. They roll first, and
    /// the rule's attempt, effects and later ids read them by id.
    pub lets: Vec<(String, Expr)>,
    pub attempt: Option<Attempt>,
    /// The rule's `cost`, paid when the action starts. Its ticks are how long the action takes.
    pub start_cost: Option<Cost>,
    /// Paid when the action ends.
    pub end_cost: Option<Cost>,
    /// Whether the start uses the actor's act. Packs default this to true.
    pub start_counts_as_act: bool,
    /// Whether the end uses the actor's act. Packs default this to false.
    pub end_counts_as_act: bool,
    /// Ticks the actor stays busy after the end.
    pub cooldown_ticks: u64,
    /// Whether the actor may cancel the action while it is under way.
    pub cancellable: bool,
    pub do_: Vec<EffectTemplate>,
    pub success: Vec<EffectTemplate>,
    pub partial: Vec<EffectTemplate>,
    pub miss: Vec<EffectTemplate>,
    pub file: String,
    pub index: usize,
}

/// An `attempt:`, a rule's or a nested one: `total` against `success_at`, with an optional lower
/// `partial_at` band.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Attempt {
    pub total: Expr,
    pub success_at: Expr,
    pub partial_at: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Verb,
    Place(String),
    Item(String),
    Cast(String),
    Story(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Verb { verb_id: String, target: TargetKind },
    Habit,
    Change(ChangeWatch),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    None,
    Actor,
    Place,
    Path,
    Item,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ChangeWatch {
    Arrive {
        place_id: String,
        subject: grammar::Subject,
    },
    Leave {
        place_id: String,
        subject: grammar::Subject,
    },
    Meter {
        id: String,
        op: cond::Op,
        bound: i64,
    },
    Flag {
        id: String,
        becomes: bool,
    },
    Item {
        id: String,
        gained: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EffectTemplate {
    Meter {
        of: grammar::Object,
        id: String,
        add: Option<Expr>,
        set: Option<Expr>,
    },
    Flag {
        of: grammar::Object,
        id: String,
        value: bool,
    },
    /// One application of modifier `id` to an actor, with magnitude `add`, lasting `ticks`.
    Modifier {
        to: grammar::Actor,
        id: String,
        add: Expr,
        ticks: Expr,
    },
    Move {
        to: MoveDestination,
        teleport: bool,
    },
    Note {
        id: String,
        to_ids: Vec<ActorId>,
        place_id: Option<PlaceId>,
        text: String,
    },
    Narrate {
        to: NarrateAudience,
        text: String,
    },
    Memory {
        to: grammar::Actor,
        text: Option<String>,
    },
    Item {
        of: grammar::Object,
        id: String,
        add: Expr,
        max: Option<Expr>,
    },
    Wield {
        subject: grammar::Actor,
        id: String,
    },
    Unwield {
        subject: grammar::Actor,
    },
    /// A nested attempt with its own outcome: `attempt` rolls on the rule's dice and is told to
    /// `by`, and its outcome picks the one list whose effects run. `self` is still the rule's
    /// actor.
    Attempt {
        by: grammar::Actor,
        attempt: Attempt,
        success: Vec<EffectTemplate>,
        partial: Vec<EffectTemplate>,
        miss: Vec<EffectTemplate>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MoveDestination {
    Target,
    Place(String),
    Via(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NarrateAudience {
    Here,
    Self_,
    Actors(Vec<ActorId>),
    /// No `to`: every present player.
    Present,
}

pub struct Rules {
    pub(crate) rules: Vec<Rule>,
}
