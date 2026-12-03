//! Journal record shapes, and the line a session has not committed yet. Committing and the bundle
//! files live in `journal`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ecs;
use crate::game::{change, RowKey, Save};
use crate::hash::compute_blake2s_tagged;
use crate::intent::Intent;
use crate::pack_defs::entity::ActorId;
use crate::rules::effect::Effect;
use crate::rules::gate;
use crate::store::rows::{self, Entries, Rows};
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
    /// The save hash this session's last committed line was checked with. `None` until it
    /// commits one.
    state_hash: Option<String>,
}

impl PendingLine {
    /// An empty line that starts at `save`.
    pub(crate) fn new(save: &Save) -> Result<Self, Reason> {
        let (_, _, header) = rows::build(save, &BTreeSet::new(), &Rows::new())?;
        Ok(Self {
            state_rev_before: save.state_rev,
            rounds: Vec::new(),
            changed_row_keys: BTreeSet::new(),
            last_added_row_keys: BTreeSet::new(),
            header,
            state_hash: None,
        })
    }

    pub(crate) fn rounds(&self) -> &[RoundRecord] {
        &self.rounds
    }

    /// Bump `world`'s `state_rev` and add `round`, which `world` has just played, with the hash of
    /// what it showed, its memory lines among it, and the rows it changed. The line keeps the hash,
    /// not the outputs. It reads the stores' histories, so call it before `accept`.
    pub(crate) fn push(
        &mut self,
        world: &mut ecs::Writer<'_, Save>,
        mut round: RoundRecord,
    ) -> Result<(), Reason> {
        world.bump_state_rev()?;
        round.memories = world.list_memories().cloned().collect();
        round.shown_hash = round.hash_shown();
        round.effects = Vec::new();
        round.refused = Vec::new();
        round.memories = Vec::new();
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
    pub(crate) fn build_line(&self, save: &Save) -> Result<(ChangeRecord, Rows), Reason> {
        let (rows, entries, header) = rows::build(save, &self.changed_row_keys, &self.header)?;
        let rounds = self.rounds.clone();
        let record = ChangeRecord {
            rules_rev: RULES_REV,
            state_rev_before: self.state_rev_before,
            state_rev_after: save.state_rev,
            rounds,
            rows,
            entries,
            ..ChangeRecord::default()
        };
        Ok((record, header))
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

/// The last line a verification reached: its round, its `state_rev`, the `pack_rev` its rounds ran
/// under, and its chain hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifiedRef {
    pub(crate) round_index: u64,
    pub(crate) state_rev: u64,
    pub(crate) pack_rev: String,
    pub(crate) chain: String,
}

/// Written at a checkpoint. `state_hash` is the Blake2s of `save.yaml` after that round.
/// `prev` and `chain` are the chain hashes before and after it, filled when it is read or
/// committed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckpointRecord {
    pub round_index: u64,
    pub state_rev: u64,
    pub state_hash: String,
    pub prev: String,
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

/// One round of a change line: what it was given, which verification plays again, and what it
/// showed. A round read back from the journal holds its inputs and `shown_hash`, the hash of what
/// it showed, and not the effects, refusals, dice, steps and memories themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RoundRecord {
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
    /// Lines for this round.
    pub memories: Vec<change::MemoryLine>,
    /// The hash of what the round showed, as `hash_shown` gives it. Empty when it showed nothing.
    #[serde(rename = "shown")]
    pub shown_hash: String,
}

impl RoundRecord {
    /// The first 16 hex digits of the Blake2s of the round's effects, refusals, memories, dice and
    /// steps. Empty when the round has none of them.
    pub(crate) fn hash_shown(&self) -> String {
        let Self {
            effects,
            refused,
            memories,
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
        compute_short_hash(&bytes)
    }
}

/// The first 16 hex digits of the Blake2s of `bytes`.
pub(crate) fn compute_short_hash(bytes: &[u8]) -> String {
    let tagged = compute_blake2s_tagged(bytes);
    let hex = tagged
        .split_once(':')
        .map_or(tagged.as_str(), |(_, hex)| hex);
    hex[..16].to_string()
}

/// One change line: the save rows and entries that changed since the line before it, and the
/// rounds that changed them, each with its own inputs and the hash of what it showed. A migrate's
/// line has no rounds. `state_hash` is the save's hash once the rows are put in, known only while
/// the line is committed. `check` is the line's stored state check, empty on a line of a closed
/// bundle. `prev` and `chain` are the chain hashes before and after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeRecord {
    pub rules_rev: u64,
    pub state_rev_before: u64,
    pub state_rev_after: u64,
    pub rounds: Vec<RoundRecord>,
    pub rows: Rows,
    pub entries: Entries,
    pub state_hash: String,
    pub check: String,
    pub prev: String,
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

/// One journal line.
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// A checkpoint of the save at `state_rev`, after round `round_index`, whose bytes hash to
/// `state_hash`. Its chain hashes are filled when it is committed.
pub(crate) fn build_checkpoint(round_index: u64, state_rev: u64, state_hash: &str) -> Record {
    Record::Checkpoint(CheckpointRecord {
        round_index,
        state_rev,
        state_hash: state_hash.to_string(),
        ..CheckpointRecord::default()
    })
}

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn find_latest_checkpoint(entries: &[Record]) -> Option<&CheckpointRecord> {
    entries.iter().rev().find_map(|entry| match entry {
        Record::Checkpoint(record) => Some(record),
        _ => None,
    })
}
