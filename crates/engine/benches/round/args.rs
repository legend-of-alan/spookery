//! The bench's flags: the cells to run, grouped into tables, and the samples of each cell.

/// Every flag, listed when a flag or value is unknown.
const USAGE: &str = "flags: --intents 0,1,4,12  --rounds 10,100,1000  --mode disk,pending  \
--actors 7,50,200  --shape quiet,simple,rolls,cascade,refused  --samples 5";

/// The most intents one round plays. An intent past it is refused `BUDGET`.
const MAX_INTENTS: usize = 12;

/// The actors the docks pack has before the bench adds any.
pub(crate) const DOCKS_ACTORS: usize = 7;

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
    /// An `overreach` intent whose second effect is refused, so the action rolls back.
    Refused,
}

/// Whether every round writes its journal line, or stays on the in-memory pending line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Disk,
    Pending,
}

/// One timed setup: a fresh docks copy shaped for it, playing `rounds` rounds in one session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    pub(crate) intents: usize,
    pub(crate) rounds: u32,
    pub(crate) mode: Mode,
    pub(crate) actors: usize,
    pub(crate) shape: Shape,
}

/// The cells printed together under one title.
pub(crate) struct Table {
    pub(crate) title: &'static str,
    pub(crate) cells: Vec<Cell>,
}

/// What the flags asked for.
pub(crate) struct Args {
    pub(crate) tables: Vec<Table>,
    pub(crate) samples: usize,
}

/// The cell each axis left out of the flags takes its value from.
const BASE: Cell = Cell {
    intents: 4,
    rounds: 100,
    mode: Mode::Disk,
    actors: DOCKS_ACTORS,
    shape: Shape::Simple,
};

/// Read the flags after the bench's name. With no axis flag, the default intents by rounds matrix
/// and stress rows. With any, the cross product of the values given, other axes from `BASE`.
pub(crate) fn parse(flags: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut axes: Vec<(String, String)> = Vec::new();
    let mut samples = 5;
    let mut flags = flags.filter(|flag| flag != "--bench");
    while let Some(flag) = flags.next() {
        let value = flags
            .next()
            .ok_or_else(|| format!("{flag} needs a value. {USAGE}"))?;
        match flag.as_str() {
            "--samples" => samples = read_number(&value)?.max(1),
            "--intents" | "--rounds" | "--mode" | "--actors" | "--shape" => {
                axes.push((flag, value))
            }
            _ => return Err(format!("unknown flag {flag}. {USAGE}")),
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
    Ok(Args { tables, samples })
}

/// The intents by rounds matrix in both modes, then the actor and shape stress rows.
fn build_default_tables() -> Vec<Table> {
    let mut matrix = Vec::new();
    for intents in [0, 1, 4, 12] {
        for rounds in [10, 100] {
            for mode in [Mode::Disk, Mode::Pending] {
                matrix.push(Cell {
                    intents,
                    rounds,
                    mode,
                    ..BASE
                });
            }
        }
    }
    let actor_rows = [50, 200].map(|actors| Cell { actors, ..BASE });
    let shape_rows = [Shape::Quiet, Shape::Rolls, Shape::Cascade, Shape::Refused]
        .map(|shape| fit_to_shape(Cell { shape, ..BASE }));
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
    let mut cells = vec![BASE];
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
        if cell.shape == Shape::Cascade && cell.intents == 0 {
            return Err("cascade needs at least 1 intent, Bram's walk".to_string());
        }
        if !unique.contains(&cell) {
            unique.push(cell);
        }
    }
    Ok(unique)
}

/// `cell` with the axis `flag` set to `value`.
fn set_axis(cell: Cell, flag: &str, value: &str) -> Result<Cell, String> {
    Ok(match flag {
        "--intents" => Cell {
            intents: read_number(value)?.min(MAX_INTENTS),
            ..cell
        },
        "--rounds" => Cell {
            rounds: read_number(value)?.try_into().map_err(|_| USAGE)?,
            ..cell
        },
        "--actors" if read_number(value)? >= DOCKS_ACTORS => Cell {
            actors: read_number(value)?,
            ..cell
        },
        "--mode" => Cell {
            mode: read_mode(value)?,
            ..cell
        },
        "--shape" => Cell {
            shape: read_shape(value)?,
            ..cell
        },
        _ => return Err(format!("{flag} {value} is out of range. {USAGE}")),
    })
}

/// `cell`, with no intents when its shape queues none.
fn fit_to_shape(cell: Cell) -> Cell {
    match cell.shape {
        Shape::Quiet => Cell { intents: 0, ..cell },
        _ => cell,
    }
}

fn read_number(value: &str) -> Result<usize, String> {
    value
        .parse()
        .map_err(|_| format!("{value} is not a number. {USAGE}"))
}

fn read_mode(value: &str) -> Result<Mode, String> {
    match value {
        "disk" => Ok(Mode::Disk),
        "pending" => Ok(Mode::Pending),
        _ => Err(format!("unknown mode {value}. {USAGE}")),
    }
}

fn read_shape(value: &str) -> Result<Shape, String> {
    match value {
        "quiet" => Ok(Shape::Quiet),
        "simple" => Ok(Shape::Simple),
        "rolls" => Ok(Shape::Rolls),
        "cascade" => Ok(Shape::Cascade),
        "refused" => Ok(Shape::Refused),
        _ => Err(format!("unknown shape {value}. {USAGE}")),
    }
}
