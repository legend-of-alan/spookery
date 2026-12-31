//! A rule: what it is attached to, what fires it, its attempt and its effects, and the list of
//! rules.

use spookery_protocol::Rotation;

use super::cond::{self, Cond};
use super::cost::Cost;
use super::entity::{ActorId, AreaId};
use super::expr::{Expr, FileLocation};
use super::grammar;
use super::grid::Position;

pub(crate) struct Rule {
    pub id: String,
    pub local_id: String,
    pub scope: Scope,
    pub kind: Kind,
    pub if_: Vec<Cond>,
    /// `factors:`, on a habit only: what its score adds up from.
    pub factors: Vec<Factor>,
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

/// One part of a habit's score: `weight`, added when every condition of `if_` holds.
pub(crate) struct Factor {
    pub weight: Expr,
    pub if_: Vec<Cond>,
    /// Where the pack file holds `weight`.
    pub file_location: Option<FileLocation>,
}

/// An `attempt:`, a rule's or a nested one: `total` against `success_at`, with an optional lower
/// `partial_at` band.
pub(crate) struct Attempt {
    pub total: Expr,
    pub success_at: Expr,
    pub partial_at: Option<Expr>,
}

#[derive(Clone, PartialEq)]
pub(crate) enum Scope {
    Verb,
    Area(String),
    Item(String),
    Cast(String),
    Story(String),
}

pub(crate) enum Kind {
    Verb { verb_id: String, target: TargetKind },
    Habit,
    Change(ChangeWatch),
}

#[derive(Clone, Copy, PartialEq)]
pub enum TargetKind {
    None,
    Actor,
    Area,
    Exit,
    Tile,
    Item,
}

pub(crate) enum ChangeWatch {
    Arrive {
        area_id: String,
        subject: grammar::Subject,
    },
    Leave {
        area_id: String,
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
    Move(MoveTemplate),
    Note {
        id: String,
        to_ids: Vec<ActorId>,
        area_id: Option<AreaId>,
        text: String,
    },
    Show {
        to: ShowAudience,
        text: String,
    },
    Memory {
        to: grammar::Actor,
        text: Option<String>,
    },
    Item {
        of: grammar::Object,
        /// The tile the item lies on, set exactly when `of` is a named area.
        position: Option<Position>,
        id: String,
        add: Expr,
        max: Option<Expr>,
    },
    Equip {
        subject: grammar::Actor,
        id: String,
    },
    Unequip {
        subject: grammar::Actor,
        id: String,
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

/// The one way a `move` effect takes its actor somewhere.
pub(crate) enum MoveTemplate {
    /// `via: target`: through the exit the player names.
    Exit,
    /// `to: target`: one step onto the adjacent tile the player names.
    Step,
    /// `teleport: true`: straight there.
    Teleport {
        to: TeleportDestination,
        rotation: Option<Rotation>,
    },
}

pub(crate) enum TeleportDestination {
    /// The tile the player names, in the actor's own area.
    Target,
    /// `to: here`, a tile of the actor's own area.
    Here(Position),
    /// Without a position, the area's `entry_tile` or its first open tile.
    Area(AreaId, Option<Position>),
}

pub(crate) enum ShowAudience {
    Here,
    Self_,
    Actors(Vec<ActorId>),
    /// No `to`: every present player.
    Present,
}

pub struct Rules {
    pub(crate) rules: Vec<Rule>,
}
