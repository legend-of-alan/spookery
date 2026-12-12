//! The bench's flags: the cells to run, grouped into tables, and how many samples of each cell.

/// Every flag, listed when a flag or value is unknown.
const USAGE: &str = "flags: --intents 0,1,4,12  --rounds 10,100,1000  --mode disk,pending  \
--actors 7,50,200  --shape quiet,simple,rolls,cascade,refused  --samples 5";

/// The most intents one round plays, as `MAX_INTENTS` in `round/stages/pick.rs` sets it. An
/// intent past it is refused `BUDGET`.
const MAX_INTENTS: usize = 12;

/// How many actors the docks pack has before the bench adds any.
pub(crate) const DOCKS_ACTOR_COUNT: usize = 7;

/// What the intents of a round do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    const ALL: [Shape; 5] = [
        Shape::Quiet,
        Shape::Simple,
        Shape::Rolls,
        Shape::Cascade,
        Shape::Refused,
    ];

    /// The shape's `--shape` value.
    pub(crate) fn name(self) -> &'static str {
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Disk,
    Pending,
}

impl Mode {
    /// Every mode, in column order.
    pub(crate) const ALL: [Mode; 2] = [Mode::Disk, Mode::Pending];

    /// The mode's `--mode` value.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Mode::Disk => "disk",
            Mode::Pending => "pending",
        }
    }
}

/// One fresh docks copy shaped by these axes, playing `rounds` rounds in one session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    pub(crate) intents: usize,
    pub(crate) rounds: u32,
    pub(crate) mode: Mode,
    pub(crate) actors: usize,
    pub(crate) shape: Shape,
}

impl Cell {
    /// The flags that run this cell alone.
    pub(crate) fn render_flags(&self) -> String {
        format!(
            "--shape {} --intents {} --rounds {} --mode {} --actors {}",
            self.shape.name(),
            self.intents,
            self.rounds,
            self.mode.name(),
            self.actors
        )
    }
}

/// The cells printed together under one title.
pub(crate) struct Table {
    pub(crate) title: &'static str,
    pub(crate) cells: Vec<Cell>,
}

/// What the flags asked for.
pub(crate) struct Args {
    pub(crate) tables: Vec<Table>,
    pub(crate) sample_count: usize,
}

/// The cell each axis left out of the flags takes its value from.
const DEFAULT_CELL: Cell = Cell {
    intents: 4,
    rounds: 100,
    mode: Mode::Disk,
    actors: DOCKS_ACTOR_COUNT,
    shape: Shape::Simple,
};

/// Read the flags after the bench's name. With no axis flag, the default intents by rounds matrix
/// and stress rows. With any, the cross product of the values given, other axes from
/// `DEFAULT_CELL`.
pub(crate) fn parse(flags: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut axes: Vec<(String, String)> = Vec::new();
    let mut sample_count = 5;
    let mut flags = flags.filter(|flag| flag != "--bench");
    while let Some(flag) = flags.next() {
        let axis_flags = ["--intents", "--rounds", "--mode", "--actors", "--shape"];
        if flag != "--samples" && !axis_flags.contains(&flag.as_str()) {
            return Err(format!("unknown flag {flag}. {USAGE}"));
        }
        let value = (flags.next()).ok_or_else(|| format!("{flag} needs a value. {USAGE}"))?;
        if flag == "--samples" {
            sample_count = parse_number(&value)?.max(1);
        } else {
            axes.push((flag, value));
        }
    }
    let tables = if axes.is_empty() {
        build_default_tables()
    } else {
        let cells = build_cross_product(&axes)?;
        vec![Table {
            title: "Cells",
            cells,
        }]
    };
    Ok(Args {
        tables,
        sample_count,
    })
}

/// The intents by rounds matrix in both modes, then the actor and shape stress rows.
fn build_default_tables() -> Vec<Table> {
    let mut matrix = Vec::new();
    for intents in [0, 1, 4, 12] {
        for rounds in [10, 100] {
            for mode in Mode::ALL {
                matrix.push(Cell {
                    intents,
                    rounds,
                    mode,
                    ..DEFAULT_CELL
                });
            }
        }
    }
    let actor_rows = [50, 200].map(|actors| Cell {
        actors,
        ..DEFAULT_CELL
    });
    let shape_rows = [Shape::Quiet, Shape::Rolls, Shape::Cascade, Shape::Refused].map(|shape| {
        fit_to_shape(Cell {
            shape,
            ..DEFAULT_CELL
        })
    });
    vec![
        Table {
            title: "Intents by rounds",
            cells: matrix,
        },
        Table {
            title: "Stress",
            cells: [&actor_rows[..], &shape_rows[..]].concat(),
        },
    ]
}

/// Every combination of the axis values in `axes`, without repeats.
fn build_cross_product(axes: &[(String, String)]) -> Result<Vec<Cell>, String> {
    let mut cells = vec![DEFAULT_CELL];
    for (flag, list) in axes {
        let mut next = Vec::new();
        for value in list.split(',') {
            for cell in &cells {
                next.push(set_axis(*cell, flag, value)?);
            }
        }
        cells = next;
    }
    let mut unique: Vec<Cell> = Vec::new();
    for cell in cells.into_iter().map(fit_to_shape) {
        if !unique.contains(&cell) {
            unique.push(cell);
        }
    }
    Ok(unique)
}

/// `cell` with the axis `flag` set to `value`.
fn set_axis(mut cell: Cell, flag: &str, value: &str) -> Result<Cell, String> {
    let render_unknown = || format!("unknown value {flag} {value}. {USAGE}");
    match flag {
        "--intents" => cell.intents = parse_number(value)?.min(MAX_INTENTS),
        "--rounds" => {
            let rounds = parse_number(value)?.try_into().ok();
            cell.rounds = rounds
                .filter(|&rounds| rounds > 0)
                .ok_or_else(render_unknown)?;
        }
        "--actors" => {
            let actors = parse_number(value)?;
            if actors < DOCKS_ACTOR_COUNT {
                return Err(render_unknown());
            }
            cell.actors = actors;
        }
        "--mode" => {
            let mode = Mode::ALL.into_iter().find(|mode| mode.name() == value);
            cell.mode = mode.ok_or_else(render_unknown)?;
        }
        _ => {
            let shape = Shape::ALL.into_iter().find(|shape| shape.name() == value);
            cell.shape = shape.ok_or_else(render_unknown)?;
        }
    }
    Ok(cell)
}

/// `cell`, with no intents when its shape queues none, and at least Bram's walk on a cascade.
fn fit_to_shape(cell: Cell) -> Cell {
    match cell.shape {
        Shape::Quiet => Cell { intents: 0, ..cell },
        Shape::Cascade => Cell {
            intents: cell.intents.max(1),
            ..cell
        },
        Shape::Simple | Shape::Rolls | Shape::Refused => cell,
    }
}

fn parse_number(value: &str) -> Result<usize, String> {
    (value.parse()).map_err(|_| format!("{value} is not a number. {USAGE}"))
}
