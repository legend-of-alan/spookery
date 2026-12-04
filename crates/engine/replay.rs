//! Walk the journal and rebuild the state it records from its rows, open a session at the journal
//! tip without writing, read the digest, verify the journal, and find the lines verification plays
//! again.

pub(crate) mod save_file;
pub(crate) mod stretch;
pub mod verification;

use std::path::Path;
use std::sync::Arc;

use crate::diagnostic::{self, Diagnostic};
use crate::game::Save;
use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::verifier;

use crate::session;
use crate::store;
use crate::store::bundle::refs;
use crate::store::journal;
use crate::store::journal::line::{self, ChangeRecord};
use crate::store::lock;
use crate::store::save;
use crate::store::save::diff;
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

impl From<&line::Record> for DivergenceKind {
    fn from(record: &line::Record) -> Self {
        match record {
            line::Record::Change(_) => Self::Change,
            line::Record::Checkpoint(_) => Self::Checkpoint,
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

impl From<crate::store::journal::Error> for Error {
    fn from(error: crate::store::journal::Error) -> Self {
        if error.reason != Reason::JournalDiverged {
            return Error::Reason(error.reason);
        }
        Divergence::new(
            DivergenceKind::Journal,
            0,
            None,
            format!("{}: {}", error.file_path, error.detail),
        )
        .into()
    }
}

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

/// Open the pack at the journal tip and write nothing, so the pack lock is not needed.
/// A read guard waits out a write in progress and drops once the session is built.
/// A crash the writer has not recovered is read as it stands.
///
/// A peeked session holds no lock, so it cannot play a round:
///
/// ```compile_fail
/// # let root = std::path::Path::new("pack");
/// let presence = spookery_engine::Presence::default();
/// spookery_engine::peek(root).unwrap().play(&presence, "");
/// ```
pub fn peek(root: &Path) -> Result<session::Session<()>, Reason> {
    let _read = lock::take_read(root)?;
    Ok(open_tip(root)?)
}

/// The host text at the journal tip: effect rows from the journal, then the meter rows.
/// One read guard covers the session and the journal read, so both come from one save.
pub fn peek_digest(root: &Path) -> Result<String, Reason> {
    let _read = lock::take_read(root)?;
    read_digest(&open_tip(root)?)
}

/// Replay the journal's `records` from `base` by their rows. `until` ignores records with a
/// later `state_rev`, so a live host cannot race a verify.
pub(crate) fn apply_journal(
    pack: &Path,
    records: &[line::Record],
    base: &[u8],
    until: Option<u64>,
) -> Result<Report, Error> {
    if !pack.join("pack.yaml").is_file() {
        return Err(Error::Reason(Reason::NotInSpec));
    }
    let base_save = save::parse_bytes(base)?;
    let base_rev = base_save.state_rev;
    let until_state_rev = until.unwrap_or_else(|| {
        records
            .iter()
            .map(line::Record::state_rev_after)
            .max()
            .unwrap_or(base_rev)
    });
    check_sequence(records, until_state_rev, base)?;
    let mut applied = 0u64;
    let mut now = base_save;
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
        base.to_vec()
    } else {
        save::emit(&now)?.into_bytes()
    };
    Ok(Report {
        state_rev: now.state_rev,
        applied,
        now_yaml,
    })
}

/// The session on the pack's `save.yaml`, checked against the pack. A save that later journal
/// records continue is a checkpoint, and resume checks the tip instead.
pub(crate) fn open(root: &Path) -> Result<session::Session<()>, Error> {
    if !root.join("pack.yaml").is_file() {
        return Err(Reason::NotInSpec.into());
    }
    let file = save_file::read(root)?.ok_or(Reason::NotInSpec)?;
    let defs = Arc::new(loader::run(root)?);
    let save = save_file::check(file, Some(&defs))?;
    Ok(session::Session::from_parts(root, save, defs)?)
}

/// The host's digest text for `session`: the effect rows of every round since the last line that
/// moved `pack_rev`, which the rules play again because a line keeps only the hash of what its
/// rounds showed, then its meter rows. When the pack files no longer hash to the tip's
/// `pack_rev`, or no round is past that line, it lists the meter rows only and plays nothing. When
/// a round plays differently from its line, it lists the meter rows only.
fn read_digest(session: &session::Session<()>) -> Result<String, Reason> {
    let root = session.root();
    let base = store::bundle::read_base(root)?;
    store::bundle::read_checked_records(root, &base).map_err(|error| error.reason)?;
    let mut played = Vec::new();
    if loader::hash(root)? == session.world().pack_rev {
        let stretch = stretch::find(root, None, Some(&base)).map_err(Reason::from)?;
        let has_round = |lines: &[line::Record]| {
            (lines.iter())
                .any(|line| matches!(line, line::Record::Change(line) if !line.rounds.is_empty()))
        };
        if let Some(stretch) = stretch.filter(|stretch| has_round(&stretch.lines)) {
            let defs = Arc::clone(session.defs());
            let mut keep = |round: &line::RoundRecord| {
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

/// The journal tip in memory: the session on `save.yaml`, checked, with the open bundle's
/// records past it put in, and the tip checked when any was. Writes nothing.
pub(crate) fn open_tip(root: &Path) -> Result<session::Session<()>, Error> {
    let (session, applied) = apply_open_records(open(root)?)?;
    if applied {
        let has_round = store::bundle::has_round(root, session.world().round_index)?;
        save::reconciliation::run(session.defs(), session.world(), has_round)?;
    }
    Ok(session)
}

/// The save in `save.yaml` when it has no dice seed and the journal is still empty. `None` when
/// it has a seed, or the journal has a checkpoint or an open bundle.
pub(crate) fn read_unseeded_save(root: &Path) -> Result<Option<Save>, Error> {
    if refs::read_latest_checkpoint(root)?.is_some()
        || store::bundle::find_open_bundle(root).is_some()
    {
        return Ok(None);
    }
    let file_save = save::parse_bytes(&save::file::read_bytes(&root.join(save::FILE))?)?;
    Ok(file_save.seed.is_empty().then_some(file_save))
}

/// The journal tip in memory and unchecked: the session on `save.yaml`, which holds the latest
/// checkpoint, with the open bundle's records past it put in.
pub(crate) fn open_tip_unchecked(root: &Path) -> Result<session::Session<()>, Error> {
    let bytes = save::file::read_bytes(&root.join(save::FILE))?;
    let defs = Arc::new(loader::run(root)?);
    let session = session::Session::from_parts(root, save::parse_bytes(&bytes)?, defs)?;
    Ok(apply_open_records(session)?.0)
}

/// The latest checkpoint's save, replayed from the journal, when `save.yaml` should hold it and
/// does not: it is missing or unreadable, a crash left it at a later line, or migrate's hand edit
/// is in it with the migrate line already written. `None` when the journal has no checkpoint,
/// `save.yaml` hashes to it, or `save.yaml` is a hand edit, which stays.
pub(crate) fn rebuild_lost_save(root: &Path) -> Result<Option<Vec<u8>>, Error> {
    let Some(latest_checkpoint_ref) = refs::read_latest_checkpoint(root)? else {
        return Ok(None);
    };
    match save::file::read_bytes(&root.join(save::FILE)) {
        Ok(bytes) => {
            if compute_blake2s_tagged(&bytes) == latest_checkpoint_ref.state_hash {
                return Ok(None);
            }
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if let Ok(file_save) = save::parse(text) {
                    let at_checkpoint = file_save.state_rev == latest_checkpoint_ref.state_rev;
                    let is_hand_edit = at_checkpoint
                        || save::emit(&file_save)
                            .map(|emitted| emitted.into_bytes())
                            .ok()
                            .as_deref()
                            != Some(bytes.as_slice());
                    let state_rev = latest_checkpoint_ref.state_rev;
                    if is_hand_edit
                        && !(at_checkpoint && is_left_by_migrate(root, text, state_rev)?)
                    {
                        return Ok(None);
                    }
                }
            }
        }
        Err(Reason::NotInSpec) => {}
        Err(reason) => return Err(reason.into()),
    }
    let records = store::bundle::read_records(root)?;
    let base = store::bundle::read_base(root)?;
    let report = apply_journal(root, &records, &base, Some(latest_checkpoint_ref.state_rev))?;
    if compute_blake2s_tagged(&report.now_yaml) != latest_checkpoint_ref.state_hash {
        return Err(build_checkpoint_divergence(
            latest_checkpoint_ref.state_rev,
            latest_checkpoint_ref.round_index,
            "state hash differed",
        )
        .with_replayed_bytes(report.now_yaml)
        .into());
    }
    Ok(Some(report.now_yaml))
}

/// Whether `text`, a save at the checkpoint `state_rev` that differs from it, is a hand edit
/// that the migrate line after the checkpoint already holds: migrate wrote its line, then a crash
/// came before it put the checkpoint back. Putting that line's rows in gives the same save from
/// `text` as from the checkpoint.
fn is_left_by_migrate(root: &Path, text: &str, state_rev: u64) -> Result<bool, Error> {
    let records = store::bundle::read_records(root)?;
    let migrate_line = records.iter().find_map(|record| match record {
        line::Record::Change(line)
            if line.state_rev_before == state_rev && line.rounds.is_empty() =>
        {
            Some(line)
        }
        _ => None,
    });
    let Some(migrate_line) = migrate_line else {
        return Ok(false);
    };
    let Ok(bytes) = save::file::read_bytes(&store::bundle::build_checkpoint_path(root, state_rev))
    else {
        return Ok(false);
    };
    let checkpoint = save::parse_bytes(&bytes)?;
    let put_in = |save: Save| {
        let save = diff::apply(save, &migrate_line.rows, &migrate_line.entries).ok()?;
        save::emit(&save).ok()
    };
    Ok(put_in(checkpoint).is_some_and(|from_checkpoint| {
        save::parse(text).ok().and_then(put_in) == Some(from_checkpoint)
    }))
}

/// `session` with the rows of each record in the open bundle past its save put in. The second
/// value is whether any record was.
fn apply_open_records(
    session: session::Session<()>,
) -> Result<(session::Session<()>, bool), Error> {
    let records = store::bundle::read_open_records(session.root())?;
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

/// Each line that moves `state_rev` up to `cap` follows the one before it, with no gap.
fn check_sequence(records: &[line::Record], cap: u64, base_bytes: &[u8]) -> Result<(), Error> {
    let mut changes: Vec<&line::Record> = (records.iter())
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
pub(crate) fn apply_record(save: Save, record: &line::Record) -> Result<Save, Error> {
    match record {
        line::Record::Change(record) => {
            if save.state_rev != record.state_rev_before {
                let bytes = save::emit(&save)?.into_bytes();
                return Err(build_change_divergence(record, "state_rev differed")
                    .with_replayed_bytes(bytes)
                    .into());
            }
            let now = diff::apply(save, &record.rows, &record.entries)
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
                if journal::bundle::compute_check(&record.chain, &state_hash) != record.check {
                    return Err(build_change_divergence(record, "state_hash differed")
                        .with_replayed_bytes(written)
                        .into());
                }
            }
            Ok(now)
        }
        line::Record::Checkpoint(record) => {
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
