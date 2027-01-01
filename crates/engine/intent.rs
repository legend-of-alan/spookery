//! Who is asking, and the action they asked the round to take.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::game::pack_defs::entity::{ActorId, AreaId};
use crate::game::pack_defs::grid::Position;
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
    Area(AreaId),
    /// An exit of the actor's area, by its id.
    Exit(String),
    /// A tile of the actor's area.
    Tile(Position),
    Actor(ActorId),
    Item(String),
}

impl Target {
    /// The target of `kind` that `token` names. A tile token that is not `x,y` is `SCHEMA`.
    pub fn new(kind: TargetKind, token: &str) -> Result<Self, Reason> {
        Ok(match kind {
            TargetKind::None => Target::Empty,
            TargetKind::Area => Target::Area(token.into()),
            TargetKind::Exit => Target::Exit(token.to_string()),
            TargetKind::Tile => Target::Tile(parse_tile(token).ok_or(Reason::Schema)?),
            TargetKind::Actor => Target::Actor(token.into()),
            TargetKind::Item => Target::Item(token.to_string()),
        })
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Target::Empty)
    }

    /// The id a verb names, or the tile as `x,y`.
    pub(crate) fn target_text(&self) -> Option<Cow<'_, str>> {
        match self {
            Target::Area(id) => Some(id.as_str().into()),
            Target::Actor(id) => Some(id.as_str().into()),
            Target::Exit(id) | Target::Item(id) => Some(id.into()),
            Target::Tile([x, y]) => Some(format!("{x},{y}").into()),
            Target::Empty => None,
        }
    }
}

/// The tile `text` spells as `Target::target_text` writes it: two decimal numbers and a comma.
fn parse_tile(text: &str) -> Option<Position> {
    let (x, y) = text.split_once(',')?;
    let position = [x.parse().ok()?, y.parse().ok()?];
    (Target::Tile(position).target_text()? == text).then_some(position)
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {
    #[serde(rename = "to", default, skip_serializing_if = "Option::is_none")]
    pub message_to: Option<Vec<ActorId>>,
    /// The GM holds the actor from the round that runs the intent, or releases it with `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<bool>,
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
    /// Empty for a GM's hold or release sent alone, which runs no rule.
    #[serde(rename = "verb", default, skip_serializing_if = "String::is_empty")]
    pub verb_id: String,
    pub target: Target,
    pub args: Args,
    pub rationale_code: String,
}

impl Intent {
    /// Whether the intent asks for a verb. A GM's hold or release sent alone does not.
    pub(crate) fn has_verb(&self) -> bool {
        !self.verb_id.is_empty()
    }

    /// The verb id the GM reads in `queued` and `status`: `hold` for a hold or release sent alone.
    pub fn as_queued_verb_id(&self) -> &str {
        if self.has_verb() {
            &self.verb_id
        } else {
            spookery_protocol::HOLD_VERB_ID
        }
    }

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
    #[serde(rename = "area")]
    area_id: Option<AreaId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "exit")]
    exit_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tile: Option<String>,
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
            Target::Area(id) => wire.area_id = Some(id),
            Target::Exit(id) => wire.exit_id = Some(id),
            Target::Tile(_) => wire.tile = target.target_text().map(Cow::into_owned),
            Target::Actor(id) => wire.actor_id = Some(id),
            Target::Item(id) => wire.item_id = Some(id),
        }
        wire
    }
}

impl TryFrom<TargetWire> for Target {
    type Error = &'static str;

    /// At most one key is set, and a tile reads `x,y`.
    fn try_from(wire: TargetWire) -> Result<Self, Self::Error> {
        let position = (wire.tile.as_deref())
            .map(|text| parse_tile(text).ok_or("tile"))
            .transpose()?;
        let mut set = [
            wire.area_id.map(Target::Area),
            wire.exit_id.map(Target::Exit),
            position.map(Target::Tile),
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
