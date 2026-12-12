//! Print the timed cells of a table, with `disk` and `pending` side by side.

use std::time::Duration;

use crate::cell::{self, Mode};

/// One cell and each sample's per-round times.
pub(crate) type Timing = (cell::Cell, Vec<Vec<Duration>>);

/// Print one row per cell with its mode set aside, with each mode's median time per round over
/// every timed round of every sample, and the median time of the last round across samples. In
/// `disk` mode a last round at a multiple of `checkpoint_every` also commits the checkpoint.
pub(crate) fn print_table(title: &str, timings: &[Timing]) {
    println!("\n{title} (µs per round: median, and median of the last round, which in disk mode commits the checkpoint every 100 rounds)");
    print_row([
        "shape",
        "actors",
        "intents",
        "rounds",
        "disk",
        "disk last",
        "pending",
        "pending last",
    ]);
    let mut printed_cells: Vec<cell::Cell> = Vec::new();
    for (cell, _) in timings {
        let disk_cell = cell::Cell {
            mode: Mode::Disk,
            ..*cell
        };
        if printed_cells.contains(&disk_cell) {
            continue;
        }
        printed_cells.push(disk_cell);
        let [disk_medians, pending_medians] = Mode::ALL.map(|mode| {
            let timing = (timings.iter())
                .find(|(timed_cell, _)| *timed_cell == cell::Cell { mode, ..disk_cell });
            let no_medians = ["-".to_string(), "-".to_string()];
            timing.map_or(no_medians, |(_, samples)| render_medians(samples))
        });
        let [disk, disk_last] = disk_medians;
        let [pending, pending_last] = pending_medians;
        print_row([
            cell.shape.as_str(),
            &cell.actors.to_string(),
            &cell.intents.to_string(),
            &cell.rounds.to_string(),
            &disk,
            &disk_last,
            &pending,
            &pending_last,
        ]);
    }
}

/// Print 8 columns: the shape left-aligned, then the rest right-aligned.
fn print_row(columns: [&str; 8]) {
    let [shape, rest @ ..] = columns;
    let padded: Vec<String> = rest.iter().map(|column| format!("{column:>13}")).collect();
    println!("{shape:<8}{}", padded.concat());
}

/// The median of every round, then the median of each sample's last round, in microseconds.
fn render_medians(samples: &[Vec<Duration>]) -> [String; 2] {
    let round_times: Vec<Duration> = samples.iter().flatten().copied().collect();
    let last_round_times: Vec<Duration> = (samples.iter())
        .filter_map(|times| times.last().copied())
        .collect();
    [round_times, last_round_times].map(|times| select_median(times).as_micros().to_string())
}

/// The middle time of `times`, which is never empty.
fn select_median(mut times: Vec<Duration>) -> Duration {
    let middle = times.len() / 2;
    *times.select_nth_unstable(middle).1
}
