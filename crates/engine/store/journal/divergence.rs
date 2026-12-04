//! A recorded line or round that did not play the same way again, as the live verification and
//! `spook verify` both report it. It does no I/O.

use crate::store::journal::line;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Change,
    Round,
    Checkpoint,
    Save,
    Journal,
    Missing,
}

impl Kind {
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

impl From<&line::Line> for Kind {
    fn from(line: &line::Line) -> Self {
        match line {
            line::Line::Change(_) => Self::Change,
            line::Line::Checkpoint(_) => Self::Checkpoint,
        }
    }
}

/// What did not play the same way again: the line's `state_rev`, the round, and what differed.
/// It displays as the line `spook verify` prints.
#[derive(Debug, PartialEq, Eq)]
pub struct Divergence {
    pub state_rev: u64,
    pub kind: Kind,
    pub round_index: Option<u64>,
    pub detail: String,
    pub replayed_bytes: Option<Vec<u8>>,
    /// The first `save.yaml` line that differs from the replayed bytes.
    pub save_line: Option<(u32, String)>,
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
            save_line: None,
        }
    }

    pub(crate) fn with_replayed_bytes(self, bytes: Vec<u8>) -> Self {
        Self {
            replayed_bytes: Some(bytes),
            ..self
        }
    }

    /// The line the host and `spook round` print when the live verification finds this.
    pub fn render_live_report(&self) -> String {
        let at = match self.round_index {
            Some(round_index) => format!("round {round_index}"),
            None => "change".to_string(),
        };
        format!(
            "verification failed: state_rev {} {at}: {}",
            self.state_rev, self.detail
        )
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

/// A change line that did not play the same way again.
pub(crate) fn build_for_change(change: &line::Change, detail: impl Into<String>) -> Divergence {
    let round_index = change.rounds.last().map(|round| round.round_index);
    build_for_line(change.state_rev_after, round_index, detail)
}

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
