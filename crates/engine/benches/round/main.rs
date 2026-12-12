//! Time one round through `Session::play` on shaped copies of the docks test pack. An unknown
//! flag lists the flags, as in `cargo bench -p spookery-engine -- --help`.

mod args;
mod cell;
mod measure;
mod pack;
mod report;

use std::process::ExitCode;

fn main() -> ExitCode {
    let bench_args = match args::parse(std::env::args().skip(1)) {
        Ok(bench_args) => bench_args,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    for table in &bench_args.tables {
        let timings: Vec<report::Timing> = (table.cells.iter())
            .map(|cell| (*cell, measure::time_cell(cell, bench_args.sample_count)))
            .collect();
        report::print_table(table.title, &timings);
    }
    ExitCode::SUCCESS
}
