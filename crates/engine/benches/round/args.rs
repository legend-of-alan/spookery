//! The bench's flags: the workloads to run, grouped into suites, and how many samples of each.

use std::num::NonZeroUsize;

use clap::builder::RangedU64ValueParser;
use clap::{Parser, ValueEnum};

use crate::workload::{Mode, Shape, Workload, DOCKS_ACTOR_COUNT};

/// The most intents one round plays, as `MAX_INTENTS` in `round/stages/pick.rs` sets it. An
/// intent past it is refused `BUDGET`.
const MAX_INTENTS: usize = 12;

/// The flags `parse` reads. The help text builds its numbers from the consts that own them.
#[derive(Parser)]
#[command(
    bin_name = "cargo bench -p spookery-engine --bench round --",
    about = format!(
        "Time one round through `Session::commit_round` on shaped copies of the docks test pack. With no \
         axis flag, run the default intents by rounds matrix and stress rows. With any, run the \
         cross product of the values given, each axis left out taking its value from `{}`.",
        DEFAULT_WORKLOAD.render_flags()
    )
)]
struct Flags {
    /// Accepts the `--bench` that `cargo bench` passes.
    #[arg(long, hide = true)]
    bench: bool,
    #[arg(
        long,
        value_delimiter = ',',
        help = format!("Queued intents per round. A value past {MAX_INTENTS} is cut to {MAX_INTENTS}")
    )]
    intents: Vec<usize>,
    /// Rounds one session commits in a row.
    #[arg(long, value_delimiter = ',', value_parser = RangedU64ValueParser::<u32>::new().range(1..))]
    rounds: Vec<u32>,
    #[arg(long, value_delimiter = ',')]
    mode: Vec<Mode>,
    #[arg(
        long,
        value_delimiter = ',',
        value_parser = RangedU64ValueParser::<usize>::new().range(DOCKS_ACTOR_COUNT as u64..),
        help = format!("Actors in the pack: the docks pack's {DOCKS_ACTOR_COUNT}, then extra NPCs")
    )]
    actors: Vec<usize>,
    #[arg(long, value_delimiter = ',')]
    shape: Vec<Shape>,
    /// How many times each workload runs.
    #[arg(long, default_value = "5")]
    samples: NonZeroUsize,
}

/// The workloads printed together under one title.
pub(crate) struct Suite {
    pub(crate) title: &'static str,
    pub(crate) workloads: Vec<Workload>,
}

/// What the flags asked for.
pub(crate) struct Args {
    pub(crate) suites: Vec<Suite>,
    pub(crate) sample_count: usize,
}

/// The workload each axis left out of the flags takes its value from.
const DEFAULT_WORKLOAD: Workload = Workload {
    intents: 4,
    rounds: 100,
    mode: Mode::Disk,
    actors: DOCKS_ACTOR_COUNT,
    shape: Shape::Simple,
};

/// Read the bench's flags. An unknown flag or value, or `--help`, exits with clap's message.
pub(crate) fn parse() -> Args {
    let flags = Flags::parse();
    let has_axis = !(flags.intents.is_empty()
        && flags.rounds.is_empty()
        && flags.mode.is_empty()
        && flags.actors.is_empty()
        && flags.shape.is_empty());
    let suites = if has_axis {
        vec![Suite {
            title: "Workloads",
            workloads: build_cross_product(&flags),
        }]
    } else {
        build_default_suites()
    };
    Args {
        suites,
        sample_count: flags.samples.get(),
    }
}

/// The intents by rounds matrix in both modes, then the actor and shape stress rows.
fn build_default_suites() -> Vec<Suite> {
    let mut matrix = Vec::new();
    for intents in [0, 1, 4, 12] {
        for rounds in [10, 100] {
            for &mode in Mode::value_variants() {
                matrix.push(Workload {
                    intents,
                    rounds,
                    mode,
                    ..DEFAULT_WORKLOAD
                });
            }
        }
    }
    let actor_rows = [50, 200].map(|actors| Workload {
        actors,
        ..DEFAULT_WORKLOAD
    });
    let habit_rows = [50, 200].map(|actors| {
        fit_to_shape(Workload {
            actors,
            shape: Shape::Habits,
            ..DEFAULT_WORKLOAD
        })
    });
    let shape_rows = [Shape::Quiet, Shape::Rolls, Shape::Cascade, Shape::Refused].map(|shape| {
        fit_to_shape(Workload {
            shape,
            ..DEFAULT_WORKLOAD
        })
    });
    vec![
        Suite {
            title: "Intents by rounds",
            workloads: matrix,
        },
        Suite {
            title: "Stress",
            workloads: [&actor_rows[..], &habit_rows[..], &shape_rows[..]].concat(),
        },
    ]
}

/// Every combination of the axis values in `flags`, each axis left out taking
/// `DEFAULT_WORKLOAD`'s value, without repeats.
fn build_cross_product(flags: &Flags) -> Vec<Workload> {
    let mut unique: Vec<Workload> = Vec::new();
    for intents in pick_values(&flags.intents, DEFAULT_WORKLOAD.intents) {
        for rounds in pick_values(&flags.rounds, DEFAULT_WORKLOAD.rounds) {
            for mode in pick_values(&flags.mode, DEFAULT_WORKLOAD.mode) {
                for actors in pick_values(&flags.actors, DEFAULT_WORKLOAD.actors) {
                    for shape in pick_values(&flags.shape, DEFAULT_WORKLOAD.shape) {
                        let workload = fit_to_shape(Workload {
                            intents: intents.min(MAX_INTENTS),
                            rounds,
                            mode,
                            actors,
                            shape,
                        });
                        if !unique.contains(&workload) {
                            unique.push(workload);
                        }
                    }
                }
            }
        }
    }
    unique
}

/// The values one axis flag gave, or `default` when it was left out.
fn pick_values<T: Copy>(values: &[T], default: T) -> Vec<T> {
    match values {
        [] => vec![default],
        _ => values.to_vec(),
    }
}

/// `workload`, with no intents when its shape queues none, and at least Bram's travel on a cascade.
fn fit_to_shape(workload: Workload) -> Workload {
    match workload.shape {
        Shape::Quiet | Shape::Habits => Workload {
            intents: 0,
            ..workload
        },
        Shape::Cascade => Workload {
            intents: workload.intents.max(1),
            ..workload
        },
        Shape::Simple | Shape::Rolls | Shape::Refused => workload,
    }
}
