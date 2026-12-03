//! Walk the journal and rebuild the state it records from its rows, verify the journal, and find
//! the lines a rules check plays again.

pub mod verification;

use std::path::Path;
use std::sync::Arc;

use crate::checker;
use crate::diagnostic::{self, Diagnostic};
use crate::game::{self, Save};
use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::session;
use crate::store;
use crate::store::journal;
use crate::store::lock::PackGuard;
use crate::store::records::{self, ChangeRecord, RulesCheckedRef};
use crate::store::save;
use crate::Reason;

#[derive(Debug)]
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub struct Report {
    pub state_rev: u64,
    pub applied: u64,
    pub now_yaml: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub enum DivergenceKind {
    Change,
    Round,
    Checkpoint,
    Save,
    Journal,
    Missing,
}

impl DivergenceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Change => "change",
            Self::Round => "round",
            Self::Checkpoint => "checkpoint",
            Self::Save => "save",
            Self::Journal => "journal",
            Self::Missing => "missing",
        }
    }
}

impl From<&records::Record> for DivergenceKind {
    fn from(entry: &records::Record) -> Self {
        match entry {
            records::Record::Change(_) => Self::Change,
            records::Record::Checkpoint(_) => Self::Checkpoint,
        }
    }
}

#[derive(Debug)]
pub struct Divergence {
    pub state_rev: u64,
    pub kind: DivergenceKind,
    pub round_index: Option<u64>,
    pub detail: String,
    pub replayed_bytes: Option<Vec<u8>>,
    /// The first `save.yaml` line that differs from the replayed bytes.
    pub save_line: Option<(u32, String)>,
}

impl Divergence {
    fn new(
        kind: DivergenceKind,
        state_rev: u64,
        round_index: Option<u64>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            state_rev,
            kind,
            round_index,
            detail: detail.into(),
            replayed_bytes: None,
            save_line: None,
        }
    }

    pub(crate) fn with_replayed_bytes(self, bytes: Vec<u8>) -> Self {
        Self {
            replayed_bytes: Some(bytes),
            ..self
        }
    }
}

impl std::fmt::Display for Divergence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "state_rev {} {}", self.state_rev, self.kind.as_str())?;
        if let Some(round) = self.round_index {
            write!(f, " {round}")?;
        }
        write!(f, ": {}", self.detail)?;
        if let Some((line_no, line)) = &self.save_line {
            write!(f, "\nsave.yaml:{line_no}: {line}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Divergence {}

impl From<checker::Failure> for Divergence {
    fn from(failure: checker::Failure) -> Self {
        let kind = match failure.round_index {
            Some(_) => DivergenceKind::Round,
            None => DivergenceKind::Change,
        };
        Divergence::new(kind, failure.state_rev, failure.round_index, failure.detail)
    }
}

#[derive(Debug)]
pub enum Error {
    Reason(Reason),
    Diverged(Divergence),
}

impl From<Divergence> for Error {
    fn from(diverged: Divergence) -> Self {
        Self::Diverged(diverged)
    }
}

impl From<Reason> for Error {
    fn from(reason: Reason) -> Self {
        Self::Reason(reason)
    }
}

impl From<Vec<Diagnostic>> for Error {
    fn from(diagnostics: Vec<Diagnostic>) -> Self {
        Self::Reason(diagnostic::find_reason(&diagnostics))
    }
}

impl From<Error> for Reason {
    fn from(error: Error) -> Self {
        match error {
            Error::Reason(reason) => reason,
            Error::Diverged(_) => Reason::JournalDiverged,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reason(reason) => write!(f, "{reason}"),
            Self::Diverged(diverged) => write!(f, "{diverged}"),
        }
    }
}

impl std::error::Error for Error {}

/// A change line that did not replay as written.
fn build_change_divergence(record: &ChangeRecord, detail: impl Into<String>) -> Divergence {
    let round_index = record.rounds.last().map(|round| round.round_index);
    let kind = match round_index {
        Some(_) => DivergenceKind::Round,
        None => DivergenceKind::Change,
    };
    Divergence::new(kind, record.state_rev_after, round_index, detail)
}

/// A checkpoint whose hash no longer matches.
pub(crate) fn build_checkpoint_divergence(
    state_rev: u64,
    round_index: u64,
    detail: impl Into<String>,
) -> Divergence {
    Divergence::new(
        DivergenceKind::Checkpoint,
        state_rev,
        Some(round_index),
        detail,
    )
}

/// Replay the journal's `entries` from the base by their rows. `from` is a directory whose
/// `state/save.yaml` replaces the base. `until` ignores entries with a later `state_rev`, so a
/// live host cannot race a verify.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn apply_journal(
    pack: &Path,
    entries: &[records::Record],
    from: Option<&Path>,
    until: Option<u64>,
) -> Result<Report, Error> {
    if !pack.join("pack.yaml").is_file() {
        return Err(Error::Reason(Reason::NotInSpec));
    }
    let base_path = pack.join(journal::BASE);
    let base_bytes = if let Some(from) = from {
        journal::read_save(&from.join(save::FILE))?
    } else if base_path.exists() {
        journal::read_save(&base_path)?
    } else {
        journal::read_save(&pack.join(save::FILE))?
    };
    let base = save::parse_bytes(&base_bytes)?;
    let base_rev = base.state_rev;
    let until_state_rev = until.unwrap_or_else(|| {
        entries
            .iter()
            .map(records::Record::state_rev_after)
            .max()
            .unwrap_or(base_rev)
    });
    check_sequence(entries, until_state_rev, &base_bytes)?;
    let mut applied = 0u64;
    let mut now = base;
    for entry in entries {
        let rev = entry.state_rev_after();
        if rev <= base_rev || rev > until_state_rev {
            continue;
        }
        now = apply_record(now, entry)?;
        if entry.changes_state() {
            applied += 1;
        }
    }
    let now_yaml = if applied == 0 {
        base_bytes
    } else {
        save::emit(&now)?.into_bytes()
    };
    Ok(Report {
        state_rev: now.state_rev,
        applied,
        now_yaml,
    })
}

/// The session on the pack's `save.yaml`, checked against the pack.
pub(crate) fn open(pack: &Path) -> Result<session::Session<()>, Error> {
    Ok(session::Session::open(pack)?)
}

/// `session`, holding the pack lock `guard`.
pub(crate) fn with_lock(session: session::Session<()>, guard: PackGuard) -> session::Session {
    session.with_lock(guard)
}

/// The host's digest text for `session`: the effect rows of every round in its journal, then
/// its meter rows.
pub(crate) fn read_digest(session: &session::Session<()>) -> Result<String, Reason> {
    let journal_records =
        journal::read_checked_records(session.root()).map_err(|error| error.reason)?;
    let mut effects = Vec::new();
    for record in &journal_records {
        let records::Record::Change(line) = record else {
            continue;
        };
        for round in &line.rounds {
            effects.extend(
                round
                    .effects
                    .iter()
                    .map(|effect| (round.round_index, effect)),
            );
        }
    }
    Ok(session.render_effects_and_meters(&effects))
}

/// `session` with the rows of each live record past its save put in. The second value is
/// whether any record was.
pub(crate) fn apply_live_records(
    session: session::Session<()>,
) -> Result<(session::Session<()>, bool), Error> {
    let entries = journal::read_live_records(session.root())?;
    let root = session.root().to_path_buf();
    let (mut now, defs) = session.into_instance().into_parts();
    let base_rev = now.state_rev;
    let mut applied = false;
    for record in &entries {
        if record.state_rev_after() <= base_rev {
            continue;
        }
        now = apply_record(now, record)?;
        applied = true;
    }
    Ok((session::Session::from_parts(&root, now, defs)?, applied))
}

/// `session`'s instance, for migrate to change and commit.
pub(crate) fn into_instance(session: session::Session<()>) -> game::Instance {
    session.into_instance()
}

impl From<crate::store::journal::Error> for Error {
    fn from(error: crate::store::journal::Error) -> Self {
        if error.reason != Reason::JournalDiverged {
            return Error::Reason(error.reason);
        }
        Divergence::new(
            DivergenceKind::Journal,
            0,
            None,
            format!("{}: {}", error.file, error.detail),
        )
        .into()
    }
}

/// Each line that moves `state_rev` up to `cap` follows the one before it, with no gap.
fn check_sequence(entries: &[records::Record], cap: u64, base_bytes: &[u8]) -> Result<(), Error> {
    let mut changes: Vec<&records::Record> = (entries.iter())
        .filter(|entry| entry.changes_state() && entry.state_rev_after() <= cap)
        .collect();
    changes.sort_by_key(|entry| entry.state_rev_after());
    let mut expected = None;
    for entry in changes {
        let rev = entry.state_rev_after();
        let before = entry.state_rev_before();
        if expected.is_some_and(|expected| before != expected) {
            let missing = expected.unwrap_or_default() + 1;
            return Err(Divergence::new(
                DivergenceKind::Missing,
                missing,
                None,
                "no journal record",
            )
            .with_replayed_bytes(base_bytes.to_vec())
            .into());
        }
        if before >= rev {
            return Err(Divergence::new(
                entry.into(),
                rev,
                entry.round_index(),
                "state_rev differed",
            )
            .with_replayed_bytes(base_bytes.to_vec())
            .into());
        }
        expected = Some(rev);
    }
    Ok(())
}

/// `save` with `entry` replayed: a change line's rows put in, its `state_rev` and save hash
/// checked, or a checkpoint's hash checked. No rule runs.
pub(crate) fn apply_record(save: Save, entry: &records::Record) -> Result<Save, Error> {
    match entry {
        records::Record::Change(record) => {
            store::check_rules_rev(record.rules_rev)?;
            if save.state_rev != record.state_rev_before {
                let bytes = save::emit(&save)?.into_bytes();
                return Err(build_change_divergence(record, "state_rev differed")
                    .with_replayed_bytes(bytes)
                    .into());
            }
            let now = (save.apply_rows(&record.rows))
                .map_err(|_| build_change_divergence(record, "the rows do not fit the save"))?;
            let written = save::emit(&now)?.into_bytes();
            if now.state_rev != record.state_rev_after
                || compute_blake2s_tagged(&written) != record.state_hash
            {
                return Err(build_change_divergence(record, "state_hash differed")
                    .with_replayed_bytes(written)
                    .into());
            }
            Ok(now)
        }
        records::Record::Checkpoint(record) => {
            let written = save::emit(&save)?.into_bytes();
            if compute_blake2s_tagged(&written) != record.state_hash {
                return Err(build_checkpoint_divergence(
                    record.state_rev,
                    record.round_index,
                    "state hash differed",
                )
                .with_replayed_bytes(written)
                .into());
            }
            Ok(save)
        }
    }
}

/// The rules check of `session`'s committed lines past the last check, or past the last line that
/// moved `pack_rev`, whichever is later. `None` when no line is past both, or when the pack files
/// no longer hash to the tip's `pack_rev`. It reads the journal back to the checkpoint before the
/// unchecked lines, and rebuilds the save they start from by its rows.
pub(crate) fn build_rules_check<Lock>(
    session: &session::Session<Lock>,
) -> Result<Option<checker::RulesCheck>, Error> {
    let root = session.root();
    let pack_rev = &session.world().pack_rev;
    if loader::hash(root)? != *pack_rev {
        return Ok(None);
    }
    let checked_ref = journal::read_rules_checked_ref(root)?;
    let state_rev = session.world().state_rev;
    if checked_ref
        .as_ref()
        .is_some_and(|checked_ref| checked_ref.state_rev == state_rev)
    {
        return Ok(None);
    }
    let mut unchecked_lines: Vec<records::Record> = Vec::new();
    let mut lines_before: Vec<records::Record> = Vec::new();
    let mut start_bytes: Option<Vec<u8>> = None;
    let mut is_unchecked = true;
    let mut next_checkpoint_rev = None;
    'bundles: for (bundle, path) in journal::list_bundles(root)?.into_iter().rev() {
        for entry in journal::read_bundle_entries(&bundle, &path)?
            .into_iter()
            .rev()
        {
            let line = match &entry {
                records::Record::Change(line) => line,
                records::Record::Checkpoint(checkpoint) if is_unchecked => {
                    next_checkpoint_rev = Some(checkpoint.state_rev);
                    continue;
                }
                records::Record::Checkpoint(checkpoint) => {
                    let checkpoint_path =
                        journal::build_checkpoint_path(root, checkpoint.state_rev);
                    start_bytes = Some(journal::read_save(&checkpoint_path)?);
                    break 'bundles;
                }
            };
            let is_checked_ref_line = checked_ref.as_ref().is_some_and(|checked_ref| {
                checked_ref.state_rev == line.state_rev_after && checked_ref.chain == line.chain
            });
            if is_unchecked && (is_checked_ref_line || line.get_pack_rev().is_some()) {
                if unchecked_lines.is_empty() {
                    return Ok(None);
                }
                is_unchecked = false;
                if next_checkpoint_rev == Some(line.state_rev_after) {
                    let checkpoint_path =
                        journal::build_checkpoint_path(root, line.state_rev_after);
                    start_bytes = Some(journal::read_save(&checkpoint_path)?);
                    break 'bundles;
                }
            }
            if is_unchecked {
                unchecked_lines.push(entry);
            } else {
                lines_before.push(entry);
            }
        }
    }
    let Some(records::Record::Change(tip)) = unchecked_lines.first() else {
        return Ok(None);
    };
    let start_bytes = match start_bytes {
        Some(bytes) => bytes,
        None => verification::read_base(root)?,
    };
    let mut save = save::parse_bytes(&start_bytes)?;
    for entry in lines_before.iter().rev() {
        if entry.state_rev_after() > save.state_rev {
            save = apply_record(save, entry)?;
        }
    }
    let last_round = unchecked_lines.iter().find_map(|entry| match entry {
        records::Record::Change(line) => line.rounds.last(),
        records::Record::Checkpoint(_) => None,
    });
    let reached_ref = RulesCheckedRef {
        round_index: last_round.map_or(save.round_index, |round| round.round_index),
        state_rev: tip.state_rev_after,
        pack_rev: pack_rev.clone(),
        chain: tip.chain.clone(),
    };
    unchecked_lines.reverse();
    Ok(Some(checker::RulesCheck {
        lines: unchecked_lines,
        save,
        defs: Arc::clone(session.defs()),
        reached_ref,
    }))
}

/// The first and last round past the last rules check that ran under a `pack_rev` other than
/// `pack_rev`, so no rules check can play them again. With no check, every round counts as past
/// it.
pub(crate) fn find_unchecked_rounds(
    entries: &[records::Record],
    base_pack_rev: &str,
    checked_ref: Option<&RulesCheckedRef>,
    pack_rev: &str,
) -> Option<(u64, u64)> {
    let mut line_pack_rev = base_pack_rev;
    let mut is_past_check = checked_ref.is_none();
    let mut unchecked: Option<(u64, u64)> = None;
    for entry in entries {
        let records::Record::Change(line) = entry else {
            continue;
        };
        if is_past_check && line_pack_rev != pack_rev {
            for round in &line.rounds {
                let first = unchecked.map_or(round.round_index, |(first, _)| first);
                unchecked = Some((first, round.round_index));
            }
        }
        line_pack_rev = line.get_pack_rev().unwrap_or(line_pack_rev);
        is_past_check |= checked_ref.is_some_and(|checked_ref| checked_ref.chain == line.chain);
    }
    unchecked
}

pub(crate) fn parse_state_rev(bytes: &[u8]) -> Result<u64, Error> {
    Ok(save::parse_bytes(bytes)?.state_rev)
}
