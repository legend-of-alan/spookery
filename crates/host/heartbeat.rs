//! The heartbeat: when the host next runs rounds.

use std::time::Duration;

use tokio::time;

/// How often a heartbeat comes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pace {
    /// Every `heartbeat_ms`, while a PC is claimed or a verb is queued.
    Live,
    /// Every `round_every_real_seconds`, while nobody holds a claim.
    Idle,
    Stopped,
}

/// Holds when the next heartbeat is due. Only one is ever due, so a slow round delays the next
/// heartbeat instead of piling them up.
pub(super) struct Heartbeat {
    live_period: Duration,
    idle_period: Duration,
    pace: Pace,
    /// `None` while no heartbeat is scheduled.
    next_at: Option<time::Instant>,
}

impl Heartbeat {
    /// A stopped heartbeat.
    pub(super) fn new(live_period: Duration, idle_period: Duration) -> Self {
        Self {
            live_period,
            idle_period,
            pace: Pace::Stopped,
            next_at: None,
        }
    }

    pub(super) fn next_at(&self) -> Option<time::Instant> {
        self.next_at
    }

    /// Keep `pace` from now on. A new pace waits one whole period first.
    pub(super) fn set_pace(&mut self, pace: Pace) {
        if self.pace != pace {
            self.pace = pace;
            self.schedule_next();
        }
    }

    /// Schedule the next heartbeat one period from now. None is scheduled when the
    /// period is too long for an `Instant` to hold.
    pub(super) fn schedule_next(&mut self) {
        let period = match self.pace {
            Pace::Live => Some(self.live_period),
            Pace::Idle => Some(self.idle_period),
            Pace::Stopped => None,
        };
        self.next_at = period.and_then(|period| time::Instant::now().checked_add(period));
    }
}
