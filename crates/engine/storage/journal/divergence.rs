//! A recorded line or round that did not play the same way again, as the verification a session
//! runs and `spook verify` both report it, and the error of putting the journal's lines in again.
//! It does no I/O.

use crate::diagnostic::{self, Diagnostic};
use crate::storage::journal;
use crate::Reason;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Change,
    Round,
    Checkpoint,
    Save,
    Journal,
    Missing,
}

impl Kind {
    pub(crate) fn as_str(&self) -> &'static str {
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

/// What did not play the same way again: the line's `state_rev`, the round, and what differed.
/// It displays as the line `spook verify` prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divergence {
    pub state_rev: u64,
    pub(crate) kind: Kind,
    pub round_index: Option<u64>,
    pub detail: String,
    pub replayed_bytes: Option<Vec<u8>>,
    /// The first `save.yaml` line that differs from the replayed bytes.
    pub save_yaml_line: Option<(u32, String)>,
}

impl Divergence {
    pub(crate) fn new(
        kind: Kind,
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
            save_yaml_line: None,
        }
    }

    pub(crate) fn with_replayed_bytes(self, bytes: Vec<u8>) -> Self {
        Self {
            replayed_bytes: Some(bytes),
            ..self
        }
    }

    /// The line the host, `spook run` and `spook round` print when the verification a session
    /// runs finds this.
    pub fn render_live_report(&self) -> String {
        format!("verification failed: {self}")
    }
}

impl std::fmt::Display for Divergence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "state_rev {} {}", self.state_rev, self.kind.as_str())?;
        if let Some(round) = self.round_index {
            write!(f, " {round}")?;
        }
        write!(f, ": {}", self.detail)?;
        if let Some((line_no, text)) = &self.save_yaml_line {
            write!(f, "\nsave.yaml:{line_no}: {text}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Divergence {}

/// A line at `state_rev` that did not play the same way again: named by its round, when it has one.
pub(crate) fn build_for_line(
    state_rev: u64,
    round_index: Option<u64>,
    detail: impl Into<String>,
) -> Divergence {
    let kind = match round_index {
        Some(_) => Kind::Round,
        None => Kind::Change,
    };
    Divergence::new(kind, state_rev, round_index, detail)
}

/// A checkpoint whose hash no longer matches.
pub(crate) fn build_for_checkpoint(
    state_rev: u64,
    round_index: u64,
    detail: impl Into<String>,
) -> Divergence {
    Divergence::new(Kind::Checkpoint, state_rev, Some(round_index), detail)
}

/// Why putting the journal's lines in again, opening the pack at its tip, or verifying it stopped:
/// a reason it was refused with, or a line that did not play the same way again.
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

impl From<journal::Error> for Error {
    fn from(error: journal::Error) -> Self {
        if error.reason != Reason::JournalDiverged {
            return Self::Reason(error.reason);
        }
        Divergence::new(
            Kind::Journal,
            0,
            None,
            format!("{}: {}", error.file_path, error.detail),
        )
        .into()
    }
}
