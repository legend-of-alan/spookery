//! Journal line shapes, the checkpoint among them, and the line a session has not committed yet.
//! A line's stored format is in `encoding`, committing is in `store::writer`, and the bundle
//! files are in `store::bundle`.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::game::ecs;
use crate::game::pack_defs::entity::ActorId;
use crate::game::{change, RowKey, Save};
use crate::intent::Intent;
use crate::rules::effect::Effect;
use crate::rules::gate;
use crate::store::save::diff::{self, Rows};
use crate::Reason;

/// The line a session has not committed yet: the rounds played since the last line, the rows they
/// changed, and the save's header and `state_rev` where the line starts.
pub(crate) struct Pending {
    state_rev_before: u64,
    rounds: Vec<Round>,
    changed_row_keys: BTreeSet<RowKey>,
    last_added_row_keys: BTreeSet<RowKey>,
    header: Rows,
    /// The save hash this session's last committed line was checked with. `None` until it
    /// commits one.
    state_hash: Option<String>,
}

impl Pending {
    /// An empty line that starts at `save`.
    pub(crate) fn new(save: &Save) -> Result<Self, Reason> {
        let (_, header) = diff::build(save, &BTreeSet::new(), &Rows::new())?;
        Ok(Self {
            state_rev_before: save.state_rev,
            rounds: Vec::new(),
            changed_row_keys: BTreeSet::new(),
            last_added_row_keys: BTreeSet::new(),
            header,
            state_hash: None,
        })
    }

    pub(crate) fn rounds(&self) -> &[Round] {
        &self.rounds
    }

    /// Bump `world`'s `state_rev` and add `round`, which `world` has just played, with the hash of
    /// what it showed, its memory lines among it, and the rows it changed. The line keeps the hash,
    /// not the outputs. It reads the stores' histories, so call it before `accept`.
    pub(crate) fn push(
        &mut self,
        world: &mut ecs::Writer<'_, Save>,
        mut round: Round,
    ) -> Result<(), Reason> {
        world.bump_state_rev()?;
        let memories: Vec<_> = world.list_memories().cloned().collect();
        round.shown_hash = round.hash_shown(&memories);
        round.effects = Vec::new();
        round.refused = Vec::new();
        round.dice = Vec::new();
        round.extra_steps = Vec::new();
        let changed = world.list_changed_row_keys().into_iter();
        self.last_added_row_keys =
            (changed.filter(|key| !self.changed_row_keys.contains(key))).collect();
        (self.changed_row_keys).extend(self.last_added_row_keys.iter().cloned());
        self.rounds.push(round);
        Ok(())
    }

    /// Take off the last round, which was rolled back, and the rows only it changed.
    pub(crate) fn pop(&mut self) {
        self.rounds.pop();
        for key in std::mem::take(&mut self.last_added_row_keys) {
            self.changed_row_keys.remove(&key);
        }
    }

    /// The line for `save`, which has played every round of it, and the header the next line
    /// starts from. The line is not stamped with a hash or a chain.
    pub(crate) fn build_change(&self, save: &Save) -> Result<(Change, Rows), Reason> {
        let (diff, header) = diff::build(save, &self.changed_row_keys, &self.header)?;
        let rounds = self.rounds.clone();
        let change = Change {
            state_rev_before: self.state_rev_before,
            state_rev_after: save.state_rev,
            rounds,
            diff,
            ..Change::default()
        };
        Ok((change, header))
    }

    /// The save hash this session's last committed line was checked with.
    pub(crate) fn state_hash(&self) -> Option<&str> {
        self.state_hash.as_deref()
    }

    /// Start the next line at `state_rev`, the line before it committed with `state_hash`, from
    /// `header`.
    pub(crate) fn restart_after(&mut self, state_rev: u64, header: Rows, state_hash: &str) {
        self.state_hash = Some(state_hash.to_string());
        self.state_rev_before = state_rev;
        self.rounds.clear();
        self.changed_row_keys.clear();
        self.last_added_row_keys.clear();
        self.header = header;
    }
}

/// Written at a checkpoint. `state_hash` is the Blake2s of `save.yaml` after that round.
/// `prev` and `chain` are the chain hashes before and after it, filled when it is read or
/// committed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checkpoint {
    pub round_index: u64,
    pub state_rev: u64,
    pub state_hash: String,
    pub prev: String,
    pub chain: String,
}

/// One step off the standard order of a round.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    EffectApplied,
    Rule(String),
    TriggerDepth,
}

/// One round of a change line: what it was given, which verification plays again, and what it
/// showed. A round read back from the journal holds its inputs and `shown_hash`, the hash of what
/// it showed, and not the effects, refusals, dice and steps themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Round {
    pub round_index: u64,
    pub presence_players: u32,
    /// Seated actor ids when the round ran.
    pub actors_present: Vec<ActorId>,
    pub last_round_at: String,
    /// The intents queued for this round, before stamping and habits, which verification plays
    /// again.
    pub intents: Vec<Intent>,
    pub refused: Vec<gate::Refusal>,
    pub effects: Vec<Effect>,
    pub fast_forward: bool,
    /// Dice lines from this round. Empty when the round rolled none.
    pub dice: Vec<String>,
    /// Steps off the standard order. Empty when the round followed it.
    pub extra_steps: Vec<Step>,
    /// The hash of what the round showed, as `hash_shown` gives it. Empty when it showed nothing.
    pub shown_hash: String,
}

impl Round {
    /// The first 16 hex digits of the Blake2s of the round's effects, refusals, `memories` (its
    /// memory lines), dice and steps. Empty when the round has none of them.
    pub(crate) fn hash_shown(&self, memories: &[change::MemoryLine]) -> String {
        let Self {
            effects,
            refused,
            dice,
            extra_steps,
            ..
        } = self;
        if effects.is_empty()
            && refused.is_empty()
            && memories.is_empty()
            && dice.is_empty()
            && extra_steps.is_empty()
        {
            return String::new();
        }
        let shown = (effects, refused, memories, dice, extra_steps);
        let bytes = serde_json::to_vec(&shown).expect("a round's output serializes");
        crate::hash::compute_blake2s_short_hex(&bytes)
    }
}

/// One change line: the save rows and entries that changed since the line before it, and the
/// rounds that changed them, each with its own inputs and the hash of what it showed. A migrate's
/// line has no rounds. `state_checksum` is the line's stored state checksum, empty on a line of a
/// closed bundle. `prev` and `chain` are the chain hashes before and after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub state_rev_before: u64,
    pub state_rev_after: u64,
    pub rounds: Vec<Round>,
    pub diff: diff::Diff,
    pub state_checksum: String,
    pub prev: String,
    pub chain: String,
}

impl Change {
    /// The `pack_rev` this line moves the save to, when it moves it.
    pub fn get_pack_rev(&self) -> Option<&str> {
        self.diff
            .rows
            .get("pack_rev")
            .and_then(serde_json::Value::as_str)
    }
}

/// One journal line.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Line {
    Change(Change),
    Checkpoint(Checkpoint),
}

impl Line {
    pub fn state_rev_after(&self) -> u64 {
        match self {
            Self::Change(change) => change.state_rev_after,
            Self::Checkpoint(checkpoint) => checkpoint.state_rev,
        }
    }

    pub fn state_rev_before(&self) -> u64 {
        match self {
            Self::Change(change) => change.state_rev_before,
            Self::Checkpoint(checkpoint) => checkpoint.state_rev,
        }
    }

    pub fn prev(&self) -> &str {
        match self {
            Self::Change(change) => &change.prev,
            Self::Checkpoint(checkpoint) => &checkpoint.prev,
        }
    }

    pub fn chain(&self) -> &str {
        match self {
            Self::Change(change) => &change.chain,
            Self::Checkpoint(checkpoint) => &checkpoint.chain,
        }
    }

    pub(crate) fn set_prev(&mut self, prev: String) {
        match self {
            Self::Change(change) => change.prev = prev,
            Self::Checkpoint(checkpoint) => checkpoint.prev = prev,
        }
    }

    pub(crate) fn set_chain(&mut self, chain: String) {
        match self {
            Self::Change(change) => change.chain = chain,
            Self::Checkpoint(checkpoint) => checkpoint.chain = chain,
        }
    }

    /// The last round the line plays or stamps. `None` for a line with no rounds.
    pub fn round_index(&self) -> Option<u64> {
        match self {
            Self::Change(change) => change.rounds.last().map(|round| round.round_index),
            Self::Checkpoint(checkpoint) => Some(checkpoint.round_index),
        }
    }

    /// A change line moves `state_rev`. A checkpoint stamps the state just written.
    pub fn changes_state(&self) -> bool {
        !matches!(self, Self::Checkpoint(_))
    }
}

/// The state checksum a line of the open bundle stores: the first 8 bytes of the Blake2s of its
/// chain and the save's hash once it is put in, as 16 hex digits.
pub(crate) fn compute_state_checksum(chain: &str, state_hash: &str) -> String {
    let bytes = [chain.as_bytes(), &[0], state_hash.as_bytes()].concat();
    crate::hash::compute_blake2s_short_hex(&bytes)
}

/// A checkpoint of the save at `state_rev`, after round `round_index`, whose bytes hash to
/// `state_hash`. Its chain hashes are filled when it is committed.
pub(crate) fn build_checkpoint(round_index: u64, state_rev: u64, state_hash: &str) -> Line {
    Line::Checkpoint(Checkpoint {
        round_index,
        state_rev,
        state_hash: state_hash.to_string(),
        ..Checkpoint::default()
    })
}

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn find_latest_checkpoint(lines: &[Line]) -> Option<&Checkpoint> {
    lines.iter().rev().find_map(|line| match line {
        Line::Checkpoint(checkpoint) => Some(checkpoint),
        _ => None,
    })
}
