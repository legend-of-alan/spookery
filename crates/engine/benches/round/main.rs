//! Time one round through `Session::play` on shaped copies of the docks test pack. An unknown
//! flag lists the flags, as in `cargo bench -p spookery-engine -- --help`.

mod args;
mod measure;
mod pack;
mod report;
mod workload;

use std::process::ExitCode;

fn main() -> ExitCode {
    let bench_args = match args::parse(std::env::args().skip(1)) {
        Ok(bench_args) => bench_args,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    for suite in &bench_args.suites {
        let timings: Vec<report::Timing> = (suite.workloads.iter())
            .map(|workload| {
                (
                    *workload,
                    measure::time_workload(workload, bench_args.sample_count),
                )
            })
            .collect();
        report::print_suite(suite.title, &timings);
    }
    ExitCode::SUCCESS
}
