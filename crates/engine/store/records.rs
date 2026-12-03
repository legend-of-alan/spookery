//! Journal record shapes, and the line a session has not committed yet. Committing and the bundle
//! files live in `journal`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ecs;
use crate::game::{change, RowKey, Save};
use crate::intent::Intent;
use crate::pack_defs::entity::ActorId;
use crate::rules::effect::Effect;
use crate::rules::gate;
use crate::store::rows::{self, Rows};
use crate::store::RULES_REV;
use crate::Reason;

/// The line a session has not committed yet: the rounds played since the last line, the rows they
/// changed, and the save's header and `state_rev` where the line starts.
pub(crate) struct PendingLine {
    state_rev_before: u64,
    rounds: Vec<RoundRecord>,
    changed_row_keys: BTreeSet<RowKey>,
    last_added_row_keys: BTreeSet<RowKey>,
    header: Rows,
}

impl PendingLine {
    /// An empty line that starts at `save`.
    pub(crate) fn new(save: &Save) -> Result<Self, Reason> {
        let (_, header) = rows::build(save, &BTreeSet::new(), &Rows::new())?;
        Ok(Self {
            state_rev_before: save.state_rev,
            rounds: Vec::new(),
            changed_row_keys: BTreeSet::new(),
            last_added_row_keys: BTreeSet::new(),
            header,
        })
    }

    pub(crate) fn rounds(&self) -> &[RoundRecord] {
        &self.rounds
    }

    /// Bump `world`'s `state_rev` and add `round`, which `world` has just played, with its memory
    /// lines and the rows it changed. It reads the stores' histories, so call it before `accept`.
    pub(crate) fn push(
        &mut self,
        world: &mut ecs::Writer<'_, Save>,
        mut round: RoundRecord,
    ) -> Result<(), Reason> {
        world.bump_state_rev()?;
        round.memories = world.list_memories().cloned().collect();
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
    pub(crate) fn build_line(&self, save: &Save) -> Result<(ChangeRecord, Rows), Reason> {
        let (rows, header) = rows::build(save, &self.changed_row_keys, &self.header)?;
        let record = ChangeRecord {
            rules_rev: RULES_REV,
            state_rev_before: self.state_rev_before,
            state_rev_after: save.state_rev,
            rounds: self.rounds.clone(),
            rows,
            state_hash: String::new(),
            prev: String::new(),
            chain: String::new(),
        };
        Ok((record, header))
    }

    /// Start the next line at `state_rev`, the line before it committed, from `header`.
    pub(crate) fn restart_after(&mut self, state_rev: u64, header: Rows) {
        self.state_rev_before = state_rev;
        self.rounds.clear();
        self.changed_row_keys.clear();
        self.last_added_row_keys.clear();
        self.header = header;
    }
}

/// The last line a rules check reached: its round, its `state_rev`, the `pack_rev` its rounds ran
/// under, and its chain hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RulesCheckedRef {
    pub(crate) round_index: u64,
    pub(crate) state_rev: u64,
    pub(crate) pack_rev: String,
    pub(crate) chain: String,
}

/// Written at a checkpoint. `state_hash` is the Blake2s of `save.yaml` after that round.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointRecord {
    pub round_index: u64,
    pub state_rev: u64,
    pub state_hash: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prev: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chain: String,
}

/// One step off the standard order of a round.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    EffectApplied,
    Rule(String),
    TriggerDepth,
}

/// One round of a change line: what it was given, which a rules check plays again, and what it
/// showed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundRecord {
    pub round_index: u64,
    pub world_time_before: u64,
    pub world_time_after: u64,
    pub presence_players: u32,
    /// Seated actor ids when the round ran.
    pub actors_present: Vec<ActorId>,
    pub last_round_at: String,
    /// The intents queued for this round, before stamping and habits, which a rules check plays
    /// again.
    pub intents: Vec<Intent>,
    pub refused: Vec<gate::Refusal>,
    pub effects: Vec<Effect>,
    pub fast_forward: bool,
    /// Dice lines from this round. Empty when the round rolled none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dice: Vec<String>,
    /// Steps off the standard order. Empty when the round followed it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_steps: Vec<Step>,
    /// Lines for this round. Empty on a record that stored none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memories: Vec<change::MemoryLine>,
}

/// One change line: the save rows that changed since the line before it, and the rounds that
/// changed them, each with its own inputs and effects. A migrate's line has no rounds.
/// `state_hash` is the save's hash once the rows are put in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeRecord {
    pub rules_rev: u64,
    pub state_rev_before: u64,
    pub state_rev_after: u64,
    /// Omitted on a migrate's line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<RoundRecord>,
    pub rows: Rows,
    pub state_hash: String,
    /// Chain hash of the previous record. Empty on a record that has not been committed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prev: String,
    /// Blake2s of `prev` and this record's bytes, not including `chain` itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chain: String,
}

impl ChangeRecord {
    /// The `pack_rev` this line moves the save to, when it moves it.
    pub fn get_pack_rev(&self) -> Option<&str> {
        self.rows
            .get("pack_rev")
            .and_then(serde_json::Value::as_str)
    }
}

/// One journal line. `kind` is its first key.
/// A new variant also goes in the match in `journal::name_the_field`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum Record {
    Change(ChangeRecord),
    Checkpoint(CheckpointRecord),
}

impl Record {
    pub fn state_rev_after(&self) -> u64 {
        match self {
            Self::Change(record) => record.state_rev_after,
            Self::Checkpoint(record) => record.state_rev,
        }
    }

    pub fn state_rev_before(&self) -> u64 {
        match self {
            Self::Change(record) => record.state_rev_before,
            Self::Checkpoint(record) => record.state_rev,
        }
    }

    pub fn prev(&self) -> &str {
        match self {
            Self::Change(record) => &record.prev,
            Self::Checkpoint(record) => &record.prev,
        }
    }

    pub fn chain(&self) -> &str {
        match self {
            Self::Change(record) => &record.chain,
            Self::Checkpoint(record) => &record.chain,
        }
    }

    pub(crate) fn set_prev(&mut self, prev: String) {
        match self {
            Self::Change(record) => record.prev = prev,
            Self::Checkpoint(record) => record.prev = prev,
        }
    }

    pub(crate) fn set_chain(&mut self, chain: String) {
        match self {
            Self::Change(record) => record.chain = chain,
            Self::Checkpoint(record) => record.chain = chain,
        }
    }

    /// The last round the record plays or stamps. `None` for a line with no rounds.
    pub fn round_index(&self) -> Option<u64> {
        match self {
            Self::Change(record) => record.rounds.last().map(|round| round.round_index),
            Self::Checkpoint(record) => Some(record.round_index),
        }
    }

    /// A change line moves `state_rev`. A checkpoint stamps the state just written.
    pub fn changes_state(&self) -> bool {
        !matches!(self, Self::Checkpoint(_))
    }
}
