//! Walk the journal and rebuild the state it records: open a session at the journal tip,
//! migrate the pack, and verify the journal.

mod startup;
pub mod verification;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::diagnostic::{self, Diagnostic};
use crate::game::{Presence, Save};
use crate::hash::compute_blake2s_tagged;
use crate::loader;
use crate::rules::effect::Effect;
use crate::session;
use crate::store;
use crate::store::journal;
use crate::store::lock::{self, PackGuard};
use crate::store::records::{self, MigrateRecord, RoundRecord};
use crate::store::save;
use crate::Reason;

impl session::Session {
    /// Open the pack at the journal tip. `save.yaml` stays the last checkpoint.
    /// Records after that checkpoint are in the live bundle, so closed bundles stay unread.
    pub fn resume(root: &Path, guard: PackGuard) -> Result<Self, Reason> {
        let session = startup::load_tip(root, &guard)?;
        let world = session.world();
        tracing::info!(
            pack_rev = world.pack_rev.as_str(),
            state_rev = world.state_rev,
            round_index = world.round_index,
            world_time = world.world_time,
            "pack opened"
        );
        Ok(session.with_lock(guard))
    }
}

impl session::Session<()> {
    /// Open the pack at the journal tip and write nothing, so the pack lock is not needed.
    /// A read guard waits out a write in progress and drops once the session is built.
    /// A crash the writer has not recovered is read as it stands.
    ///
    /// A peeked session holds no lock, so it cannot play a round:
    ///
    /// ```compile_fail
    /// # let root = std::path::Path::new("pack");
    /// let presence = spookery_engine::Presence::default();
    /// spookery_engine::Session::peek(root).unwrap().play(&presence, "");
    /// ```
    pub fn peek(root: &Path) -> Result<session::Session<()>, Reason> {
        let _read = lock::take_read(root)?;
        Ok(startup::peek_tip(root)?)
    }

    /// The host text at the journal tip: effect rows from the journal, then the meter rows.
    /// One read guard covers the session and the journal read, so both come from one save.
    pub fn peek_digest(root: &Path) -> Result<String, Reason> {
        let _read = lock::take_read(root)?;
        startup::peek_tip(root)?.read_digest()
    }
}

/// Migrate the journal tip. A save that the journal has not passed is migrated as it stands, and
/// before round 1 the starting save is built again from the pack.
pub fn migrate_pack(pack: &Path) -> Result<(), Reason> {
    let guard = lock::take(pack)?;
    startup::choose_seed(pack, &guard)?;
    let (mut instance, restarts_replay) = startup::load_instance_to_migrate(pack, &guard)?;
    let (defs, mut world) = instance.split_mut();
    store::commit_migrate(pack, defs, &mut world, restarts_replay, &guard)?;
    Ok(())
}

#[derive(Debug)]
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub struct Report {
    pub state_rev: u64,
    pub applied: u64,
    pub now_yaml: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub enum DivergenceKind {
    Round,
    Migrate,
    Checkpoint,
    Save,
    Journal,
    Missing,
}

impl DivergenceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Round => "round",
            Self::Migrate => "migrate",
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
            records::Record::Round(_) => Self::Round,
            records::Record::Migrate(_) => Self::Migrate,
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

    fn with_replayed_bytes(self, bytes: Vec<u8>) -> Self {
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

/// A round record that did not replay as written.
fn build_round_divergence(record: &RoundRecord, detail: impl Into<String>) -> Divergence {
    Divergence::new(
        DivergenceKind::Round,
        record.state_rev_after,
        Some(record.round_index),
        detail,
    )
}

/// A checkpoint whose hash no longer matches.
fn build_checkpoint_divergence(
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

/// Replay the journal's `entries`. `from` is a directory whose `state/save.yaml` replaces
/// the base. `until` ignores entries with a later `state_rev`, so a live host cannot race
/// a verify.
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
        let now_yaml = journal::read_save(&pack.join(save::FILE))?;
        if entries.is_empty() {
            return Ok(Report {
                state_rev: parse_state_rev(&now_yaml)?,
                applied: 0,
                now_yaml,
            });
        }
        now_yaml
    };
    let base_rev = parse_state_rev(&base_bytes)?;
    let until_state_rev = until.unwrap_or_else(|| {
        entries
            .iter()
            .map(records::Record::state_rev_after)
            .max()
            .unwrap_or(base_rev)
    });
    check_sequence(
        entries,
        until_state_rev,
        base_rev,
        from.is_none(),
        &base_bytes,
    )?;
    let mut applied = 0u64;
    let needs_apply = entries.iter().any(|entry| {
        let rev = entry.state_rev_after();
        entry.changes_state() && rev > base_rev && rev <= until_state_rev
    });
    if !needs_apply {
        return Ok(Report {
            state_rev: base_rev,
            applied: 0,
            now_yaml: base_bytes,
        });
    }
    let mut session = open_at(pack, &base_bytes)?;
    for entry in entries.iter() {
        let rev = entry.state_rev_after();
        if rev <= base_rev || rev > until_state_rev {
            continue;
        }
        apply_record(&mut session, entry)?;
        if entry.changes_state() {
            applied += 1;
        }
    }
    Ok(Report {
        state_rev: session.world().state_rev,
        applied,
        now_yaml: emit_save_bytes(&session)?,
    })
}

/// A replay session at `base` with the pack's defs.
fn open_at(pack: &Path, base: &[u8]) -> Result<session::Session<()>, Error> {
    let save = parse_save_bytes(base)?;
    let defs = loader::run(pack)?;
    Ok(session::Session::from_parts(pack, save, Arc::new(defs)))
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

fn check_sequence(
    entries: &[records::Record],
    cap: u64,
    base_rev: u64,
    engine_base: bool,
    base_bytes: &[u8],
) -> Result<(), Error> {
    let mut changes: Vec<(u64, u64, usize)> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        if !entry.changes_state() {
            continue;
        }
        let rev = entry.state_rev_after();
        if rev > cap {
            continue;
        }
        changes.push((rev, entry.state_rev_before(), index));
    }
    changes.sort_by_key(|change| change.0);
    let missing = |expected| {
        Divergence::new(DivergenceKind::Missing, expected, None, "no journal record")
            .with_replayed_bytes(base_bytes.to_vec())
    };
    let mut expected = 1u64;
    for (rev, before, index) in changes {
        if rev != expected {
            return Err(missing(expected).into());
        }
        let entry = &entries[index];
        if before.saturating_add(1) != rev {
            return Err(Divergence::new(
                entry.into(),
                rev,
                entry.round_index(),
                "state_rev differed",
            )
            .with_replayed_bytes(base_bytes.to_vec())
            .into());
        }
        if engine_base && rev == base_rev {
            check_base_migrate(entry, base_bytes)?;
        }
        expected += 1;
    }
    if cap > 0 && expected.saturating_sub(1) != cap {
        return Err(missing(expected).into());
    }
    Ok(())
}

fn check_base_migrate(entry: &records::Record, base_bytes: &[u8]) -> Result<(), Error> {
    let records::Record::Migrate(record) = entry else {
        return Err(Divergence::new(
            entry.into(),
            entry.state_rev_after(),
            entry.round_index(),
            "base record is not a migrate",
        )
        .with_replayed_bytes(base_bytes.to_vec())
        .into());
    };
    let migrate_diverged = |detail| {
        Divergence::new(
            DivergenceKind::Migrate,
            record.state_rev_after,
            None,
            detail,
        )
        .with_replayed_bytes(base_bytes.to_vec())
    };
    if record.state_hash != compute_blake2s_tagged(base_bytes) {
        return Err(migrate_diverged("state_hash differed").into());
    }
    let base_state = parse_save_bytes(base_bytes)?;
    if record.pack_rev_after != base_state.pack_rev {
        return Err(migrate_diverged("pack_rev differed").into());
    }
    Ok(())
}

fn apply_record(session: &mut session::Session<()>, entry: &records::Record) -> Result<(), Error> {
    match entry {
        records::Record::Round(record) => apply_recorded_round(session, record),
        records::Record::Migrate(record) => apply_migrate(session, record),
        records::Record::Checkpoint(record) => {
            let written = emit_save_bytes(session)?;
            if compute_blake2s_tagged(&written) != record.state_hash {
                return Err(build_checkpoint_divergence(
                    record.state_rev,
                    record.round_index,
                    "state hash differed",
                )
                .with_replayed_bytes(written)
                .into());
            }
            Ok(())
        }
    }
}

fn apply_recorded_round(
    session: &mut session::Session<()>,
    record: &RoundRecord,
) -> Result<(), Error> {
    store::check_rules_rev(record.rules_rev)?;
    if session.world().round_index + 1 != record.round_index {
        return Err(build_round_divergence(record, "round_index differed").into());
    }
    let presence = Presence {
        players: record.presence_players,
        actors_present: record.actors_present.clone(),
    };
    let replayed_effects =
        (session.replay_round(&presence, &record.last_round_at, &record.intents))
            .map(|output| output.effects)
            .map_err(|code| Divergence {
                replayed_bytes: emit_save_bytes(session).ok(),
                ..build_round_divergence(record, code.as_str())
            })?;
    let effect_diff = find_effect_diff(&record.effects, &replayed_effects);
    if session.world().state_rev != record.state_rev_after {
        return Err(Divergence {
            replayed_bytes: emit_save_bytes(session).ok(),
            ..build_round_divergence(record, "state_rev differed")
        }
        .into());
    }
    let written = emit_save_bytes(session)?;
    if compute_blake2s_tagged(&written) != record.state_hash {
        let detail = effect_diff.unwrap_or_else(|| "state_hash differed".to_string());
        return Err(build_round_divergence(record, detail)
            .with_replayed_bytes(written)
            .into());
    }
    if let Some(detail) = effect_diff {
        return Err(build_round_divergence(record, detail).into());
    }
    Ok(())
}

pub(crate) fn find_effect_diff(logged: &[Effect], replayed: &[Effect]) -> Option<String> {
    let count = logged.len().max(replayed.len());
    for index in 0..count {
        let left = logged.get(index);
        let right = replayed.get(index);
        if left == right {
            continue;
        }
        return Some(format!(
            "effect {index} differed: logged {} replayed {}",
            left.map(ToString::to_string)
                .unwrap_or_else(|| "none".into()),
            right
                .map(ToString::to_string)
                .unwrap_or_else(|| "none".into()),
        ));
    }
    None
}

fn apply_migrate(session: &mut session::Session<()>, record: &MigrateRecord) -> Result<(), Error> {
    let diverged = |detail| {
        Divergence::new(
            DivergenceKind::Migrate,
            record.state_rev_after,
            None,
            detail,
        )
    };
    if session.world().pack_rev != record.pack_rev_before {
        return Err(diverged("pack_rev differed").into());
    }
    if record.restarts_replay {
        let path = journal::build_checkpoint_path(session.root(), record.state_rev_after);
        let bytes = fs::read(path).map_err(|_| diverged("missing snapshot"))?;
        if compute_blake2s_tagged(&bytes) != record.state_hash {
            return Err(diverged("state_hash differed")
                .with_replayed_bytes(bytes)
                .into());
        }
        let (root, defs) = (session.root().to_path_buf(), Arc::clone(session.defs()));
        *session = session::Session::from_parts(&root, parse_save_bytes(&bytes)?, defs);
        return Ok(());
    }
    session.migrate(record)?;
    let bytes = save::emit(session.world())?.into_bytes();
    if compute_blake2s_tagged(&bytes) != record.state_hash {
        return Err(diverged("state_hash differed")
            .with_replayed_bytes(bytes)
            .into());
    }
    Ok(())
}

fn parse_save_bytes(bytes: &[u8]) -> Result<Save, Error> {
    let text = std::str::from_utf8(bytes).map_err(|_| Reason::Schema)?;
    Ok(save::parse(text)?)
}

fn parse_state_rev(bytes: &[u8]) -> Result<u64, Error> {
    Ok(parse_save_bytes(bytes)?.state_rev)
}

fn emit_save_bytes<Lock>(session: &session::Session<Lock>) -> Result<Vec<u8>, Error> {
    Ok(save::emit(session.world())?.into_bytes())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::apply_journal;
    use crate::store::journal;
    use crate::testing::copy_pack;
    use crate::testing::play_empty_round;

    #[test]
    fn two_replays_in_one_process_do_not_collide() {
        let pack = copy_pack("docks", "replay-collide");
        play_empty_round(&pack);
        let entries = journal::read_records(&pack).unwrap();
        let left = apply_journal(&pack, &entries, None, None).unwrap();
        let right = apply_journal(&pack, &entries, None, None).unwrap();
        assert_eq!(left.now_yaml, right.now_yaml);
        assert_eq!(left.applied, 1);
        assert_eq!(right.applied, 1);
        assert_eq!(left.state_rev, 1);
        let _ = fs::remove_dir_all(&pack);
    }
}
