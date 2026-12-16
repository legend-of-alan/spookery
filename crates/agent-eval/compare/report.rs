//! The report `compare::run` writes as JSON and prints as a table: each case's verdicts and
//! their counts per dimension.

use std::fmt;

use serde::Serialize;

use crate::judge::{self, Verdict};
use crate::trial::Outcome;

/// What `compare::run` decided, as the `--out` file holds it. Display is the terminal table.
#[derive(Default, Serialize)]
pub struct Report {
    /// Each case either side holds, by id.
    pub(super) cases: Vec<CaseVerdicts>,
    /// Each dimension's counts over every case.
    total: Vec<Tally>,
    /// How many paired trials of each side did not end `done`.
    pub(super) not_done_counts: SideCounts,
}

/// One case's verdicts and their counts.
#[derive(Serialize)]
pub(super) struct CaseVerdicts {
    case_id: String,
    tally: Vec<Tally>,
    pairs: Vec<JudgedPair>,
    /// The verdict on the two sets of trials, when 2 or more pairs were judged.
    pub(super) variety: Option<judge::Decision>,
    unjudged_pairs: Vec<UnjudgedPair>,
}

/// One dimension's counts: the pairs or sets judged, and how many each verdict got.
#[derive(Default, Serialize)]
struct Tally {
    dimension: &'static str,
    pair_count: u32,
    a: u32,
    b: u32,
    tie: u32,
    unsure: u32,
}

#[derive(Serialize)]
struct JudgedPair {
    trial_index: u32,
    #[serde(flatten)]
    decision: judge::Decision,
}

/// A pair where either trial did not end `done`, with both outcomes.
#[derive(Serialize)]
struct UnjudgedPair {
    trial_index: u32,
    a: &'static str,
    b: &'static str,
}

#[derive(Default, Serialize)]
pub(super) struct SideCounts {
    pub(super) a: u32,
    pub(super) b: u32,
}

impl Report {
    /// Counts each dimension's verdicts over every case into the total.
    pub(super) fn count_totals(&mut self) {
        self.total = count_verdicts(self.cases.iter().flat_map(CaseVerdicts::decisions));
    }
}

impl CaseVerdicts {
    pub(super) fn new(case_id: &str) -> Self {
        CaseVerdicts {
            case_id: case_id.to_string(),
            tally: Vec::new(),
            pairs: Vec::new(),
            variety: None,
            unjudged_pairs: Vec::new(),
        }
    }

    pub(super) fn add_pair(&mut self, trial_index: u32, decision: judge::Decision) {
        self.pairs.push(JudgedPair {
            trial_index,
            decision,
        });
    }

    pub(super) fn add_unjudged(&mut self, trial_index: u32, a: &Outcome, b: &Outcome) {
        self.unjudged_pairs.push(UnjudgedPair {
            trial_index,
            a: a.as_str(),
            b: b.as_str(),
        });
    }

    /// Counts each dimension's verdicts over the case's decisions.
    pub(super) fn count(&mut self) {
        self.tally = count_verdicts(self.decisions());
    }

    /// Each pair's decision, then the variety decision.
    fn decisions(&self) -> impl Iterator<Item = &judge::Decision> {
        (self.pairs.iter().map(|pair| &pair.decision)).chain(&self.variety)
    }
}

/// Each dimension's counts over `decisions`, in the judge's dimension order, leaving out a
/// dimension no decision has.
fn count_verdicts<'a>(decisions: impl Iterator<Item = &'a judge::Decision>) -> Vec<Tally> {
    let mut tallies: Vec<Tally> = (judge::TRIAL_DIMENSIONS.iter())
        .chain(judge::SET_DIMENSIONS)
        .map(|&dimension| Tally {
            dimension,
            ..Tally::default()
        })
        .collect();
    for (dimension, verdict) in decisions.flat_map(|decision| &decision.verdicts) {
        let tally = (tallies.iter_mut())
            .find(|tally| tally.dimension == *dimension)
            .expect("the judge only asks for its own dimensions");
        tally.pair_count += 1;
        *match verdict {
            Verdict::A => &mut tally.a,
            Verdict::B => &mut tally.b,
            Verdict::Tie => &mut tally.tie,
            Verdict::Unsure => &mut tally.unsure,
        } += 1;
    }
    tallies.retain(|tally| tally.pair_count > 0);
    tallies
}

impl fmt::Display for Report {
    /// The header, one row per case and dimension and one total row per dimension, then each
    /// unsure verdict, each pair not judged, and each side's count of trials not `done`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let case_width = (self.cases.iter())
            .map(|case| case.case_id.len())
            .chain(["total".len()])
            .max()
            .unwrap_or_default()
            + 3;
        let mut write_row = |cells: [String; 7]| {
            let [case_id, dimension, pair_count, a, b, tie, unsure] = cells;
            writeln!(
                formatter,
                "{case_id:<case_width$}{dimension:<21}{pair_count:>5}{a:>3}{b:>3}{tie:>5}{unsure:>8}"
            )
        };
        write_row(["case", "dimension", "pairs", "A", "B", "tie", "unsure"].map(String::from))?;
        let case_rows = (self.cases.iter())
            .flat_map(|case| (case.tally.iter()).map(|tally| (case.case_id.as_str(), tally)));
        let total_rows = self.total.iter().map(|tally| ("total", tally));
        for (case_id, tally) in case_rows.chain(total_rows) {
            let counts = [tally.pair_count, tally.a, tally.b, tally.tie, tally.unsure];
            let [pair_count, a, b, tie, unsure] = counts.map(|count| count.to_string());
            let dimension = tally.dimension.to_string();
            write_row([
                case_id.to_string(),
                dimension,
                pair_count,
                a,
                b,
                tie,
                unsure,
            ])?;
        }
        for case in &self.cases {
            let pairs = (case.pairs.iter()).map(|pair| {
                (
                    format!("{}/{}", case.case_id, pair.trial_index),
                    &pair.decision,
                )
            });
            let variety = (case.variety.iter()).map(|decision| (case.case_id.clone(), decision));
            for (subject, decision) in pairs.chain(variety) {
                for (dimension, verdict) in &decision.verdicts {
                    if *verdict == Verdict::Unsure {
                        writeln!(formatter, "unsure: {subject} {dimension}")?;
                    }
                }
            }
            for pair in &case.unjudged_pairs {
                writeln!(
                    formatter,
                    "not judged: {}/{} A {}, B {}",
                    case.case_id, pair.trial_index, pair.a, pair.b
                )?;
            }
        }
        let SideCounts { a, b } = &self.not_done_counts;
        writeln!(formatter, "not done: A {a}, B {b}")
    }
}
