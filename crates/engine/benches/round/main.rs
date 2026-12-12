//! Time one round through `Session::play` on shaped copies of the docks test pack. An unknown
//! flag lists the flags, as in `cargo bench -p spookery-engine -- --help`.

mod args;
mod measure;
mod pack;
mod report;

use std::process::ExitCode;

fn main() -> ExitCode {
    let parsed = match args::parse(std::env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    let mut timed = Vec::new();
    for cell in parsed.tables.iter().flat_map(|table| &table.cells) {
        match measure::time_cell(cell, parsed.samples) {
            Ok(samples) => timed.push((*cell, samples)),
            Err(message) => {
                eprintln!("{message}");
                return ExitCode::FAILURE;
            }
        }
    }
    report::print_tables(&parsed.tables, &timed);
    ExitCode::SUCCESS
}
