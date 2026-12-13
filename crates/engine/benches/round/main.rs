//! The round bench. `cargo bench -p spookery-engine --bench round -- --help` says what it times
//! and lists the flags.

mod args;
mod measure;
mod pack;
mod report;
mod workload;

fn main() {
    let bench_args = args::parse();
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
}
