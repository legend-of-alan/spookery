//! Journal line shapes, the checkpoint among them, the line a session has not committed yet, and
//! putting lines in again by their rows. A line's stored format is in `encoding`, committing is in
//! `storage::writer`, and the bundle files are in `storage::bundle`.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::game::ecs;
use crate::game::pack_defs::entity::ActorId;
use crate::game::{change, RowKey, Save};
use crate::hash::compute_blake2s_tagged;
use crate::intent::Intent;
use crate::rules::effect::Effect;
use crate::rules::gate;
use crate::storage::journal::divergence::{self, Divergence};
use crate::storage::save;
use crate::storage::save::diff::{self, Rows};
use crate::Reason;

/// The line a session has not committed yet: the rounds committed since the last line, the rows they
/// changed, and the save's header, `state_rev` and `round_index` where the line starts.
pub(crate) struct Pending {
    state_rev_before: u64,
    round_index_before: u64,
    rounds: Vec<Round>,
    changed_row_keys: BTreeSet<RowKey>,
    last_added_row_keys: BTreeSet<RowKey>,
    header: Rows,
    /// The save hash this session's last committed line was checked with. `None` until it
    /// commits one.
    state_hash: Option<String>,
    /// Whether the last checkpoint this session committed has files left to write.
    pub(crate) is_checkpoint_unwritten: bool,
}

impl Pending {
    /// An empty line that starts at `save`.
    pub(crate) fn new(save: &Save) -> Result<Self, Reason> {
        let (_, header) = diff::build(save, &BTreeSet::new(), &Rows::new())?;
        Ok(Self {
            state_rev_before: save.state_rev,
            round_index_before: save.round_index,
            rounds: Vec::new(),
            changed_row_keys: BTreeSet::new(),
            last_added_row_keys: BTreeSet::new(),
            header,
            state_hash: None,
            is_checkpoint_unwritten: false,
        })
    }

    pub(crate) fn rounds(&self) -> &[Round] {
        &self.rounds
    }

    /// Bump `world`'s `state_rev` and add `round`, which `world` has just run, with the hash of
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

    /// The line for `save`, which has run every round of it, and the header the next line
    /// starts from. The line is not stamped with a hash.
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

    /// The round the line before this one ended at.
    pub(crate) fn round_index_before(&self) -> u64 {
        self.round_index_before
    }

    /// The save hash this session's last committed line was checked with.
    pub(crate) fn state_hash(&self) -> Option<&str> {
        self.state_hash.as_deref()
    }

    /// Start the next line at `save`, whose header is `header`, the line before it committed with
    /// `state_hash`.
    pub(crate) fn restart_after(&mut self, save: &Save, header: Rows, state_hash: &str) {
        self.state_hash = Some(state_hash.to_string());
        self.state_rev_before = save.state_rev;
        self.round_index_before = save.round_index;
        self.rounds.clear();
        self.changed_row_keys.clear();
        self.last_added_row_keys.clear();
        self.header = header;
    }
}

/// Written at a checkpoint. `state_hash` is the Blake2s of `save.yaml` after that round.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub round_index: u64,
    pub state_rev: u64,
    pub state_hash: String,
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
    /// Claimed actor ids when the round ran.
    pub actors_present: Vec<ActorId>,
    pub last_round_at: String,
    /// The intents queued for this round, before stamping and habits, which verification plays
    /// again.
    pub intents: Vec<Intent>,
    pub refused: Vec<gate::Refusal>,
    pub effects: Vec<Effect>,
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
/// line has no rounds. `checksum` is the line's stored checksum, empty on a line of a
/// closed bundle, and `text_hash` the text hash of its stored text, once it is read or committed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub state_rev_before: u64,
    pub state_rev_after: u64,
    pub rounds: Vec<Round>,
    pub diff: diff::Diff,
    pub checksum: String,
    pub text_hash: String,
}

impl Change {
    /// The `pack_rev` this line moves the save to, when it moves it.
    pub fn get_pack_rev(&self) -> Option<&str> {
        self.diff
            .rows
            .get("pack_rev")
            .and_then(serde_json::Value::as_str)
    }

    /// What did not play the same way again on this line: `detail`, named by its last round.
    pub(crate) fn build_divergence(&self, detail: impl Into<String>) -> Divergence {
        let round_index = self.rounds.last().map(|round| round.round_index);
        divergence::build_for_line(self.state_rev_after, round_index, detail)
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

    /// `save` with this line put in: a change line's rows put in and its `state_rev` checked, and
    /// on a line of the open bundle its checksum, or a checkpoint's hash checked. No rule runs.
    pub(crate) fn apply(&self, save: Save) -> Result<Save, divergence::Error> {
        match self {
            Self::Change(change) => {
                if save.state_rev != change.state_rev_before {
                    let bytes = save::emit(&save)?.into_bytes();
                    return Err(change
                        .build_divergence("state_rev differed")
                        .with_replayed_bytes(bytes)
                        .into());
                }
                let next_save = diff::apply(save, &change.diff)
                    .map_err(|_| change.build_divergence("the rows do not fit the save"))?;
                if next_save.state_rev != change.state_rev_after {
                    let written = save::emit(&next_save)?.into_bytes();
                    return Err(change
                        .build_divergence("state_rev differed")
                        .with_replayed_bytes(written)
                        .into());
                }
                if !change.checksum.is_empty() {
                    let written = save::emit(&next_save)?.into_bytes();
                    let state_hash = compute_blake2s_tagged(&written);
                    if compute_checksum(&change.text_hash, &state_hash) != change.checksum {
                        return Err(change
                            .build_divergence("state_hash differed")
                            .with_replayed_bytes(written)
                            .into());
                    }
                }
                Ok(next_save)
            }
            Self::Checkpoint(checkpoint) => {
                let written = save::emit(&save)?.into_bytes();
                if compute_blake2s_tagged(&written) != checkpoint.state_hash {
                    return Err(divergence::build_for_checkpoint(
                        checkpoint.state_rev,
                        checkpoint.round_index,
                        "state hash differed",
                    )
                    .with_replayed_bytes(written)
                    .into());
                }
                Ok(save)
            }
        }
    }
}

/// The checksum a line of the open bundle stores: the first 8 bytes of the Blake2s of its
/// text hash and the save's hash once it is put in, as 16 hex digits.
pub(crate) fn compute_checksum(text_hash: &str, state_hash: &str) -> String {
    let bytes = [text_hash.as_bytes(), &[0], state_hash.as_bytes()].concat();
    crate::hash::compute_blake2s_short_hex(&bytes)
}

/// A checkpoint of the save at `state_rev`, after round `round_index`, whose bytes hash to
/// `state_hash`.
pub(crate) fn build_checkpoint(round_index: u64, state_rev: u64, state_hash: &str) -> Line {
    Line::Checkpoint(Checkpoint {
        round_index,
        state_rev,
        state_hash: state_hash.to_string(),
    })
}

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn find_latest_checkpoint(lines: &[Line]) -> Option<&Checkpoint> {
    lines.iter().rev().find_map(|line| match line {
        Line::Checkpoint(checkpoint) => Some(checkpoint),
        _ => None,
    })
}

/// The `state_rev` the save has once every line that ends at or before round `round_index` is
/// in: the `state_rev` before the first change line whose last round is past it, or after the
/// last line when none is. A line with no round, such as a migrate, that follows the round is
/// in. Lines at or before `base_state_rev`, the base's, are left out, and with none left it is
/// `base_state_rev`.
pub(crate) fn find_state_rev_after_round(
    lines: &[Line],
    round_index: u64,
    base_state_rev: u64,
) -> u64 {
    let mut state_rev = base_state_rev;
    for line in lines {
        let Line::Change(change) = line else {
            continue;
        };
        if change.state_rev_after <= base_state_rev {
            continue;
        }
        let last_round_index = change.rounds.last().map(|round| round.round_index);
        if last_round_index.is_some_and(|line_round_index| line_round_index > round_index) {
            break;
        }
        state_rev = change.state_rev_after;
    }
    state_rev
}

impl From<&Line> for divergence::Kind {
    fn from(line: &Line) -> Self {
        match line {
            Line::Change(_) => Self::Change,
            Line::Checkpoint(_) => Self::Checkpoint,
        }
    }
}

/// What putting the journal's lines in from a base save reached: its `state_rev`, how many change
/// lines it put in, and the save's bytes.
#[derive(Debug)]
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub struct Report {
    pub state_rev: u64,
    pub change_line_count: u64,
    pub replayed_yaml: Vec<u8>,
}

/// Put the journal's `lines` in from `base` by their rows. `until_state_rev` ignores lines with a
/// later `state_rev`.
pub(crate) fn apply_journal(
    lines: &[Line],
    base: &[u8],
    until_state_rev: Option<u64>,
) -> Result<Report, divergence::Error> {
    let base_save = save::parse_bytes(base)?;
    let base_rev = base_save.state_rev;
    let last_state_rev = until_state_rev.unwrap_or_else(|| {
        lines
            .iter()
            .map(Line::state_rev_after)
            .max()
            .unwrap_or(base_rev)
    });
    check_sequence(lines, base_rev, Some(last_state_rev), base)?;
    let mut change_line_count = 0u64;
    let mut replayed_save = base_save;
    for line in lines {
        let rev = line.state_rev_after();
        if rev <= base_rev || rev > last_state_rev {
            continue;
        }
        replayed_save = line.apply(replayed_save)?;
        if line.changes_state() {
            change_line_count += 1;
        }
    }
    let replayed_yaml = if change_line_count == 0 {
        base.to_vec()
    } else {
        save::emit(&replayed_save)?.into_bytes()
    };
    Ok(Report {
        state_rev: replayed_save.state_rev,
        change_line_count,
        replayed_yaml,
    })
}

/// Each line that moves `state_rev` past `base_rev`, the base's, follows the one before it, the
/// first the base, with no gap. `until_state_rev` ignores lines with a later `state_rev`.
pub(crate) fn check_sequence<'j>(
    lines: impl IntoIterator<Item = &'j Line>,
    base_rev: u64,
    until_state_rev: Option<u64>,
    base_bytes: &[u8],
) -> Result<(), divergence::Error> {
    let mut changes: Vec<&Line> = (lines.into_iter())
        .filter(|line| {
            let rev = line.state_rev_after();
            let is_in_range = rev > base_rev && until_state_rev.is_none_or(|until| rev <= until);
            line.changes_state() && is_in_range
        })
        .collect();
    changes.sort_by_key(|line| line.state_rev_after());
    let mut expected = base_rev;
    for line in changes {
        let rev = line.state_rev_after();
        let before = line.state_rev_before();
        if before != expected {
            let missing = expected + 1;
            return Err(Divergence::new(
                divergence::Kind::Missing,
                missing,
                None,
                "no journal line",
            )
            .with_replayed_bytes(base_bytes.to_vec())
            .into());
        }
        if before >= rev {
            return Err(Divergence::new(
                line.into(),
                rev,
                line.round_index(),
                "state_rev differed",
            )
            .with_replayed_bytes(base_bytes.to_vec())
            .into());
        }
        expected = rev;
    }
    Ok(())
}
