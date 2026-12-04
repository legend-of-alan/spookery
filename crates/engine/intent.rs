//! Who is asking, and the action they asked the round to take.

use serde::{Deserialize, Serialize};

use crate::game::pack_defs::entity::{ActorId, PathId, PlaceId};
use crate::game::pack_defs::rule::TargetKind;
use crate::Reason;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Engine,
    Player,
    Gm,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "TargetWire", into = "TargetWire")]
pub enum Target {
    #[default]
    Empty,
    Place(PlaceId),
    Path(PathId),
    Actor(ActorId),
    Item(String),
}

impl Target {
    pub fn new(kind: TargetKind, token: &str) -> Self {
        let token = token.to_string();
        match kind {
            TargetKind::None => Target::Empty,
            TargetKind::Place => Target::Place(token.into()),
            TargetKind::Path => Target::Path(token.into()),
            TargetKind::Actor => Target::Actor(token.into()),
            TargetKind::Item => Target::Item(token),
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Target::Empty)
    }

    /// The id a verb names.
    pub(crate) fn token(&self) -> Option<&str> {
        match self {
            Target::Place(id) => Some(id.as_str()),
            Target::Actor(id) => Some(id.as_str()),
            Target::Path(id) => Some(id.as_str()),
            Target::Item(id) => Some(id),
            Target::Empty => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {
    #[serde(rename = "to", default, skip_serializing_if = "Option::is_none")]
    pub message_to: Option<Vec<ActorId>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub id: String,
    pub round_index: u64,
    /// Who acts. A change rule that watches a world change runs with no one.
    #[serde(rename = "actor", default, skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<ActorId>,
    pub source: Source,
    #[serde(rename = "verb")]
    pub verb_id: String,
    pub target: Target,
    pub args: Args,
    pub rationale_code: String,
}

impl Intent {
    /// An intent with no message recipients and no rationale.
    pub(crate) fn new(
        id: String,
        round_index: u64,
        actor_id: Option<ActorId>,
        source: Source,
        verb_id: &str,
        target: Target,
    ) -> Self {
        Self {
            id,
            round_index,
            actor_id,
            source,
            verb_id: verb_id.to_string(),
            target,
            args: Args::default(),
            rationale_code: String::new(),
        }
    }

    /// `actor_id`'s line `verb_id token` for the round after `round_index`, the save's current
    /// round. The id is the line's, so the queue can refuse it by id before the rule it picks
    /// shapes the target, which starts empty. A `round_index` of `u64::MAX` is `SCHEMA`.
    pub(crate) fn player(
        world_id: &str,
        round_index: u64,
        actor_id: &ActorId,
        verb_id: &str,
        token: Option<&str>,
    ) -> Result<Self, Reason> {
        let next_round_index = round_index.checked_add(1).ok_or(Reason::Schema)?;
        let line = match token {
            Some(token) => format!("{verb_id} {token}"),
            None => verb_id.to_string(),
        };
        Ok(Self::new(
            hash(world_id, next_round_index, actor_id.as_str(), &line),
            next_round_index,
            Some(actor_id.clone()),
            Source::Player,
            verb_id,
            Target::Empty,
        ))
    }

    /// The engine running `actor_id`'s habit `local_id` in round `round_index`.
    pub(crate) fn habit(
        world_id: &str,
        round_index: u64,
        actor_id: &ActorId,
        local_id: &str,
    ) -> Self {
        Self::new(
            hash(world_id, round_index, actor_id.as_str(), local_id),
            round_index,
            Some(actor_id.clone()),
            Source::Engine,
            local_id,
            Target::Empty,
        )
    }

    /// The engine firing change rule `rule_id` in round `round_index`: for `subject_id` as
    /// `trigger:<rule>:<actor>`, or for a world change, with no subject, as `trigger:<rule>`.
    pub(crate) fn trigger(round_index: u64, subject_id: Option<&ActorId>, rule_id: &str) -> Self {
        let id = match subject_id {
            Some(actor_id) => format!("trigger:{rule_id}:{actor_id}"),
            None => format!("trigger:{rule_id}"),
        };
        Self::new(
            id,
            round_index,
            subject_id.cloned(),
            Source::Engine,
            rule_id,
            Target::Empty,
        )
    }

    /// The end of `actor_id`'s timed action in round `round_index`, as `end:<actor>`, with the
    /// source, verb and target it started with.
    pub(crate) fn end(
        round_index: u64,
        actor_id: &ActorId,
        source: Source,
        verb_id: &str,
        target: Target,
    ) -> Self {
        Self::new(
            format!("end:{actor_id}"),
            round_index,
            Some(actor_id.clone()),
            source,
            verb_id,
            target,
        )
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetWire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "place")]
    place_id: Option<PlaceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "path")]
    path_id: Option<PathId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "actor")]
    actor_id: Option<ActorId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "item")]
    item_id: Option<String>,
}

impl From<Target> for TargetWire {
    fn from(target: Target) -> Self {
        let mut wire = Self::default();
        match target {
            Target::Empty => {}
            Target::Place(id) => wire.place_id = Some(id),
            Target::Path(id) => wire.path_id = Some(id),
            Target::Actor(id) => wire.actor_id = Some(id),
            Target::Item(id) => wire.item_id = Some(id),
        }
        wire
    }
}

impl TryFrom<TargetWire> for Target {
    type Error = &'static str;

    /// At most one key is set.
    fn try_from(wire: TargetWire) -> Result<Self, Self::Error> {
        let mut set = [
            wire.place_id.map(Target::Place),
            wire.path_id.map(Target::Path),
            wire.actor_id.map(Target::Actor),
            wire.item_id.map(Target::Item),
        ]
        .into_iter()
        .flatten();
        match (set.next(), set.next()) {
            (None, _) => Ok(Target::Empty),
            (Some(target), None) => Ok(target),
            (Some(_), Some(_)) => Err("target"),
        }
    }
}

/// Blake2s of `world|round|actor|line`: a player's line for the round after the save's,
/// or a habit's local id for the save's round.
fn hash(world_id: &str, round_index: u64, actor_id: &str, line: &str) -> String {
    crate::hash::compute_blake2s_hex(
        format!("{world_id}|{round_index}|{actor_id}|{line}").as_bytes(),
    )
}
