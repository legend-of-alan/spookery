//! Print the timed cells as tables, with `disk` and `pending` side by side.

use std::time::Duration;

use crate::args::{Cell, Mode, Table};

/// One cell and each sample's per-round times.
pub(crate) type Timed = (Cell, Vec<Vec<Duration>>);

/// Print each table: one row per cell setup, with each mode's median time per round over every
/// timed round of every sample, and the median time of the last round across samples.
pub(crate) fn print_tables(tables: &[Table], timed: &[Timed]) {
    for table in tables {
        println!(
            "\n{} (µs per round: median, and median of the last round)",
            table.title
        );
        println!(
            "{:<8} {:>6} {:>7} {:>6} {:>12} {:>10} {:>15} {:>13}",
            "shape",
            "actors",
            "intents",
            "rounds",
            "disk median",
            "disk last",
            "pending median",
            "pending last"
        );
        let mut printed: Vec<Cell> = Vec::new();
        for cell in &table.cells {
            let setup = Cell {
                mode: Mode::Disk,
                ..*cell
            };
            if printed.contains(&setup) {
                continue;
            }
            printed.push(setup);
            let [disk, pending] = [Mode::Disk, Mode::Pending].map(|mode| {
                let found = timed
                    .iter()
                    .find(|(timed_cell, _)| *timed_cell == Cell { mode, ..setup });
                found.map_or_else(
                    || format!("{:>10} {:>9}", "-", "-"),
                    |(_, samples)| format_medians(samples),
                )
            });
            println!(
                "{:<8} {:>6} {:>7} {:>6} {:>12} {:>15}",
                format!("{:?}", cell.shape).to_lowercase(),
                cell.actors,
                cell.intents,
                cell.rounds,
                disk,
                pending
            );
        }
    }
}

/// The median of every round, then the median of each sample's last round, in microseconds.
fn format_medians(samples: &[Vec<Duration>]) -> String {
    let every_round: Vec<Duration> = samples.iter().flatten().copied().collect();
    let last_rounds: Vec<Duration> = samples
        .iter()
        .filter_map(|times| times.last().copied())
        .collect();
    format!(
        "{:>10} {:>9}",
        find_median(every_round).as_micros(),
        find_median(last_rounds).as_micros()
    )
}

fn find_median(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times.get(times.len() / 2).copied().unwrap_or_default()
}
