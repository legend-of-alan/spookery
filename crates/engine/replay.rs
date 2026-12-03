//! Walk the journal and rebuild the state it records from its rows, verify the journal, and find
//! the lines verification plays again. Read the save with what the journal says about it, and open
//! a session on it.

pub(crate) mod stretch;
pub mod verification;

use std::path::Path;
use std::sync::Arc;

use crate::diagnostic::{self, Diagnostic};
use crate::game::{self, Save};
use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::verifier;

use crate::session;
use crate::store::bundle;
use crate::store::journal::{self, refs};
use crate::store::lock::PackGuard;
use crate::store::records::{self, ChangeRecord};
use crate::store::rows;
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
    fn from(record: &records::Record) -> Self {
        match record {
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

impl From<verifier::Failure> for Divergence {
    fn from(failure: verifier::Failure) -> Self {
        build_line_divergence(failure.state_rev, failure.round_index, failure.detail)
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
    build_line_divergence(record.state_rev_after, round_index, detail)
}

/// A line at `state_rev` that did not replay as written: named by its round, when it has one.
fn build_line_divergence(
    state_rev: u64,
    round_index: Option<u64>,
    detail: impl Into<String>,
) -> Divergence {
    let kind = match round_index {
        Some(_) => DivergenceKind::Round,
        None => DivergenceKind::Change,
    };
    Divergence::new(kind, state_rev, round_index, detail)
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

/// Replay the journal's `records` from the base by their rows. `from` is a directory whose
/// `state/save.yaml` replaces the base. `until` ignores records with a later `state_rev`, so a
/// live host cannot race a verify.
pub(crate) fn apply_journal(
    pack: &Path,
    records: &[records::Record],
    from: Option<&Path>,
    until: Option<u64>,
) -> Result<Report, Error> {
    if !pack.join("pack.yaml").is_file() {
        return Err(Error::Reason(Reason::NotInSpec));
    }
    let base_bytes = read_base(pack, from)?;
    let base = save::parse_bytes(&base_bytes)?;
    let base_rev = base.state_rev;
    let until_state_rev = until.unwrap_or_else(|| {
        records
            .iter()
            .map(records::Record::state_rev_after)
            .max()
            .unwrap_or(base_rev)
    });
    check_sequence(records, until_state_rev, &base_bytes)?;
    let mut applied = 0u64;
    let mut now = base;
    for record in records {
        let rev = record.state_rev_after();
        if rev <= base_rev || rev > until_state_rev {
            continue;
        }
        now = apply_record(now, record)?;
        if record.changes_state() {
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

/// The base a replay of `pack` starts from: the `state/save.yaml` of `from` when it is given.
pub(crate) fn read_base(pack: &Path, from: Option<&Path>) -> Result<Vec<u8>, Reason> {
    match from {
        Some(from) => journal::read_save(&from.join(save::FILE)),
        None => journal::read_base(pack),
    }
}

/// The pack's `save.yaml`: its bytes, the save they hold, and what the journal and the pack files
/// say about that save.
pub(crate) struct SaveFile {
    pub(crate) bytes: Vec<u8>,
    pub(crate) save: Save,
    pub(crate) facts: save::Facts,
}

/// Read the pack's `save.yaml` and the facts `save::check_file` checks it against. `None` when
/// the pack has no save.
pub(crate) fn read_save_file(pack: &Path) -> Result<Option<SaveFile>, Vec<Diagnostic>> {
    let bytes = match journal::read_save(&pack.join(save::FILE)) {
        Ok(bytes) => bytes,
        Err(Reason::NotInSpec) => return Ok(None),
        Err(reason) => {
            let detail = "state/save.yaml could not be read";
            let hint = "check that the file is readable";
            return Err(vec![
                Diagnostic::error(save::FILE, reason, detail, hint).at_key_path("schema")
            ]);
        }
    };
    let save = save::parse_bytes(&bytes)?;
    let open_records = journal::read_open_records(pack);
    let open_lines = open_records.as_deref().unwrap_or_default();
    let later_lines: Vec<&ChangeRecord> = (open_lines.iter())
        .filter(|record| record.state_rev_after() > save.state_rev)
        .filter_map(|record| match record {
            records::Record::Change(line) => Some(line),
            records::Record::Checkpoint(_) => None,
        })
        .collect();
    let tip_pack_rev = (later_lines.iter().rev())
        .find_map(|line| line.get_pack_rev())
        .unwrap_or(&save.pack_rev)
        .to_string();
    let has_later_migrate = later_lines.iter().any(|line| line.rounds.is_empty());
    let has_later_line = !later_lines.is_empty();
    let facts = save::Facts {
        pack_hash: loader::hash(pack),
        tip_pack_rev,
        has_later_migrate,
        has_later_line: open_records.map(|_| has_later_line),
        is_edit_of_latest_checkpoint: refs::is_edit_of_latest_checkpoint(
            pack,
            save.state_rev,
            &bytes,
        ),
        has_round: journal::has_round(pack, save.round_index),
    };
    Ok(Some(SaveFile { bytes, save, facts }))
}

/// The session on the pack's `save.yaml`, checked against the pack. A save that later journal
/// records continue is a checkpoint, and resume checks the tip instead.
pub(crate) fn open(pack: &Path) -> Result<session::Session<()>, Error> {
    if !pack.join("pack.yaml").is_file() {
        return Err(Reason::NotInSpec.into());
    }
    let file = read_save_file(pack)?.ok_or(Reason::NotInSpec)?;
    let defs = Arc::new(loader::run(pack)?);
    let save = save::check_file(file.save, &file.bytes, Some(&defs), file.facts)?;
    Ok(session::Session::from_parts(pack, save, defs)?)
}

/// `session`, holding the pack lock `guard`.
pub(crate) fn with_lock(session: session::Session<()>, guard: PackGuard) -> session::Session {
    session.with_lock(guard)
}

/// The host's digest text for `session`: the effect rows of every round since the last line that
/// moved `pack_rev`, which the rules play again because a line keeps only the hash of what its
/// rounds showed, then its meter rows. When the pack files no longer hash to the tip's
/// `pack_rev`, or no round is past that line, it lists the meter rows only and plays nothing. When
/// a round plays differently from its line, it lists the meter rows only.
pub(crate) fn read_digest(session: &session::Session<()>) -> Result<String, Reason> {
    let root = session.root();
    journal::read_checked_records(root).map_err(|error| error.reason)?;
    let mut played = Vec::new();
    if loader::hash(root)? == session.world().pack_rev {
        let stretch = stretch::find(root, None, None).map_err(Reason::from)?;
        let has_round = |lines: &[records::Record]| {
            (lines.iter()).any(
                |line| matches!(line, records::Record::Change(line) if !line.rounds.is_empty()),
            )
        };
        if let Some(stretch) = stretch.filter(|stretch| has_round(&stretch.lines)) {
            let defs = Arc::clone(session.defs());
            let mut keep = |round: &records::RoundRecord| {
                let effects = round.effects.iter().cloned();
                played.extend(effects.map(|effect| (round.round_index, effect)));
            };
            if verifier::run_with(&stretch.lines, stretch.save, defs, &mut keep).is_err() {
                played.clear();
            }
        }
    }
    let effects: Vec<_> = (played.iter())
        .map(|(round_index, effect)| (*round_index, effect))
        .collect();
    Ok(session.render_effects_and_meters(&effects))
}

/// `session` with the rows of each record in the open bundle past its save put in. The second
/// value is whether any record was.
pub(crate) fn apply_open_records(
    session: session::Session<()>,
) -> Result<(session::Session<()>, bool), Error> {
    let records = journal::read_open_records(session.root())?;
    let root = session.root().to_path_buf();
    let (mut now, defs) = session.into_instance().into_parts();
    let base_rev = now.state_rev;
    let mut applied = false;
    for record in &records {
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
fn check_sequence(records: &[records::Record], cap: u64, base_bytes: &[u8]) -> Result<(), Error> {
    let mut changes: Vec<&records::Record> = (records.iter())
        .filter(|record| record.changes_state() && record.state_rev_after() <= cap)
        .collect();
    changes.sort_by_key(|record| record.state_rev_after());
    let mut expected = None;
    for record in changes {
        let rev = record.state_rev_after();
        let before = record.state_rev_before();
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
                record.into(),
                rev,
                record.round_index(),
                "state_rev differed",
            )
            .with_replayed_bytes(base_bytes.to_vec())
            .into());
        }
        expected = Some(rev);
    }
    Ok(())
}

/// `save` with `record` replayed: a change line's rows put in and its `state_rev` checked, and on a
/// line of the open bundle its state check, or a checkpoint's hash checked. No rule runs.
pub(crate) fn apply_record(save: Save, record: &records::Record) -> Result<Save, Error> {
    match record {
        records::Record::Change(record) => {
            if save.state_rev != record.state_rev_before {
                let bytes = save::emit(&save)?.into_bytes();
                return Err(build_change_divergence(record, "state_rev differed")
                    .with_replayed_bytes(bytes)
                    .into());
            }
            let now = rows::apply(save, &record.rows, &record.entries)
                .map_err(|_| build_change_divergence(record, "the rows do not fit the save"))?;
            if now.state_rev != record.state_rev_after {
                let written = save::emit(&now)?.into_bytes();
                return Err(build_change_divergence(record, "state_rev differed")
                    .with_replayed_bytes(written)
                    .into());
            }
            if !record.check.is_empty() {
                let written = save::emit(&now)?.into_bytes();
                let state_hash = compute_blake2s_tagged(&written);
                if bundle::compute_check(&record.chain, &state_hash) != record.check {
                    return Err(build_change_divergence(record, "state_hash differed")
                        .with_replayed_bytes(written)
                        .into());
                }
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

pub(crate) fn parse_state_rev(bytes: &[u8]) -> Result<u64, Error> {
    Ok(save::parse_bytes(bytes)?.state_rev)
}
