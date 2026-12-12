//! A workload: the axes of one timed run, and the shapes and modes it takes.

/// How many actors the docks pack has before the bench adds any.
pub(crate) const DOCKS_ACTOR_COUNT: usize = 7;

/// What the intents of a round do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// No intents, so the round only advances time and records.
    Quiet,
    /// `wait` intents, which do nothing.
    Simple,
    /// `strike` intents between actors in one place, each rolling dice.
    Rolls,
    /// Bram walks on or off the street, whose change rules set or clear flags `a`, `b` and `c`.
    Cascade,
    /// `overreach` intents whose second effect is refused, so each action rolls back.
    Refused,
}

impl Shape {
    /// Every shape, in `--shape` order.
    pub(crate) const ALL: [Shape; 5] = [
        Shape::Quiet,
        Shape::Simple,
        Shape::Rolls,
        Shape::Cascade,
        Shape::Refused,
    ];

    /// The shape's `--shape` value.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Shape::Quiet => "quiet",
            Shape::Simple => "simple",
            Shape::Rolls => "rolls",
            Shape::Cascade => "cascade",
            Shape::Refused => "refused",
        }
    }
}

/// Whether every round writes its journal line, or stays on the in-memory pending line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Disk,
    Pending,
}

impl Mode {
    /// Every mode, in column order.
    pub(crate) const ALL: [Mode; 2] = [Mode::Disk, Mode::Pending];

    /// The mode's `--mode` value.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Mode::Disk => "disk",
            Mode::Pending => "pending",
        }
    }
}

/// The axes of one timed run: the docks copy `pack::build` shapes from them, and the `rounds`
/// rounds one session plays on it.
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
            self.shape.as_str(),
            self.intents,
            self.rounds,
            self.mode.as_str(),
            self.actors
        )
    }
}
