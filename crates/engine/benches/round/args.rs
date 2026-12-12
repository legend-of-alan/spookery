//! The bench's flags: the workloads to run, grouped into suites, and how many samples of each.

use crate::workload::{Mode, Shape, Workload, DOCKS_ACTOR_COUNT};

/// Every flag, listed when a flag or value is unknown.
const USAGE: &str = "flags: --intents 0,1,4,12  --rounds 10,100,1000  --mode disk,pending  \
--actors 7,50,200  --shape quiet,simple,rolls,cascade,refused  --samples 5";

/// The most intents one round plays, as `MAX_INTENTS` in `round/stages/pick.rs` sets it. An
/// intent past it is refused `BUDGET`.
const MAX_INTENTS: usize = 12;

/// The flags that each set one axis of a workload.
const AXIS_FLAGS: [&str; 5] = ["--intents", "--rounds", "--mode", "--actors", "--shape"];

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

/// Read the flags after the bench's name. With no axis flag, the default intents by rounds matrix
/// and stress rows. With any, the cross product of the values given, other axes from
/// `DEFAULT_WORKLOAD`.
pub(crate) fn parse(flags: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut axes: Vec<(String, String)> = Vec::new();
    let mut sample_count = 5;
    let mut flags = flags.filter(|flag| flag != "--bench");
    while let Some(flag) = flags.next() {
        if flag != "--samples" && !AXIS_FLAGS.contains(&flag.as_str()) {
            return Err(render_unknown_flag(&flag));
        }
        let value = (flags.next()).ok_or_else(|| format!("{flag} needs a value. {USAGE}"))?;
        if flag == "--samples" {
            sample_count = parse_positive(&flag, &value)?;
        } else {
            axes.push((flag, value));
        }
    }
    let suites = if axes.is_empty() {
        build_default_suites()
    } else {
        let workloads = build_cross_product(&axes)?;
        vec![Suite {
            title: "Workloads",
            workloads,
        }]
    };
    Ok(Args {
        suites,
        sample_count,
    })
}

/// The intents by rounds matrix in both modes, then the actor and shape stress rows.
fn build_default_suites() -> Vec<Suite> {
    let mut matrix = Vec::new();
    for intents in [0, 1, 4, 12] {
        for rounds in [10, 100] {
            for mode in Mode::ALL {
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
            workloads: [&actor_rows[..], &shape_rows[..]].concat(),
        },
    ]
}

/// Every combination of the axis values in `axes`, without repeats.
fn build_cross_product(axes: &[(String, String)]) -> Result<Vec<Workload>, String> {
    let mut workloads = vec![DEFAULT_WORKLOAD];
    for (flag, values) in axes {
        let mut next = Vec::new();
        for value in values.split(',') {
            for workload in &workloads {
                next.push(set_axis(*workload, flag, value)?);
            }
        }
        workloads = next;
    }
    let mut unique: Vec<Workload> = Vec::new();
    for workload in workloads.into_iter().map(fit_to_shape) {
        if !unique.contains(&workload) {
            unique.push(workload);
        }
    }
    Ok(unique)
}

/// `workload` with the axis `flag` set to `value`.
fn set_axis(mut workload: Workload, flag: &str, value: &str) -> Result<Workload, String> {
    let render_unknown = || render_unknown_value(flag, value);
    match flag {
        "--intents" => workload.intents = parse_number(value)?.min(MAX_INTENTS),
        "--rounds" => {
            workload.rounds = parse_positive(flag, value)?
                .try_into()
                .map_err(|_| render_unknown())?;
        }
        "--actors" => {
            let actors = parse_number(value)?;
            if actors < DOCKS_ACTOR_COUNT {
                return Err(render_unknown());
            }
            workload.actors = actors;
        }
        "--mode" => {
            let mode = Mode::ALL.into_iter().find(|mode| mode.as_str() == value);
            workload.mode = mode.ok_or_else(render_unknown)?;
        }
        "--shape" => {
            let shape = Shape::ALL.into_iter().find(|shape| shape.as_str() == value);
            workload.shape = shape.ok_or_else(render_unknown)?;
        }
        _ => return Err(render_unknown_flag(flag)),
    }
    Ok(workload)
}

/// `workload`, with no intents when its shape queues none, and at least Bram's walk on a cascade.
fn fit_to_shape(workload: Workload) -> Workload {
    match workload.shape {
        Shape::Quiet => Workload {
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

/// `value` as a number above 0.
fn parse_positive(flag: &str, value: &str) -> Result<usize, String> {
    let number = parse_number(value)?;
    (number > 0)
        .then_some(number)
        .ok_or_else(|| render_unknown_value(flag, value))
}

fn parse_number(value: &str) -> Result<usize, String> {
    (value.parse()).map_err(|_| format!("{value} is not a number. {USAGE}"))
}

fn render_unknown_flag(flag: &str) -> String {
    format!("unknown flag {flag}. {USAGE}")
}

fn render_unknown_value(flag: &str, value: &str) -> String {
    format!("unknown value {flag} {value}. {USAGE}")
}
