//! A workload: the axes of one timed run, and the shapes and modes it takes.

use clap::ValueEnum;

/// How many actors the docks pack has before the bench adds any.
pub(crate) const DOCKS_ACTOR_COUNT: usize = 7;

/// What the intents of a round do.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Shape {
    /// No intents, so the round only advances time and records.
    Quiet,
    /// No intents, with a player present and every NPC on scored habits.
    Habits,
    /// `wait` intents, which do nothing.
    Simple,
    /// `strike` intents between actors in one area, each rolling dice.
    Rolls,
    /// Bram travels to or from the street, whose change rules set or clear flags `a`, `b` and `c`.
    Cascade,
    /// `overreach` intents whose second effect is refused, so each action rolls back.
    Refused,
}

/// Whether every round writes its journal line, or stays on the in-memory pending line.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Mode {
    /// Every round writes its journal line.
    Disk,
    /// Every round stays on the in-memory pending line.
    Pending,
}

/// The axes of one timed run: the docks copy `pack::build` shapes from them, and the `rounds`
/// rounds one session commits on it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Workload {
    pub(crate) intents: usize,
    pub(crate) rounds: u32,
    pub(crate) mode: Mode,
    pub(crate) actors: usize,
    pub(crate) shape: Shape,
}

impl Workload {
    /// The flags that run this workload alone.
    pub(crate) fn render_flags(&self) -> String {
        format!(
            "--shape {} --intents {} --rounds {} --mode {} --actors {}",
            render_flag_value(self.shape),
            self.intents,
            self.rounds,
            render_flag_value(self.mode),
            self.actors
        )
    }
}

/// The flag value clap reads as `value`, such as `cascade` or `pending`.
pub(crate) fn render_flag_value(value: impl ValueEnum) -> String {
    let possible_value = value.to_possible_value();
    let possible_value = possible_value.expect("no variant is skipped");
    possible_value.get_name().to_string()
}
