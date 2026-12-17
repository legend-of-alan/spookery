//! The report `compare::run` writes as JSON, whose `Display` is the terminal table: each
//! case's decisions and their counts per dimension.

use std::fmt;

use serde::Serialize;

use crate::judge::{self, Verdict};
use crate::trial::{self, Outcome};

/// What `compare::run` decided, as the `--out` file holds it.
#[derive(Serialize)]
pub struct Report {
    /// Each case either side holds, by id.
    cases: Vec<CaseVerdicts>,
    /// Each dimension's counts over every case.
    totals: Vec<VerdictCounts>,
    /// How many paired trials of each side did not end `done`.
    not_done_counts: SideCounts,
}

/// One case's decisions and their counts.
#[derive(Serialize)]
pub(super) struct CaseVerdicts {
    case_id: String,
    verdict_counts: Vec<VerdictCounts>,
    judged_pairs: Vec<JudgedPair>,
    /// The decision on the two sets of trials, when 2 or more pairs were judged.
    variety: Option<judge::Decision>,
    unjudged_pairs: Vec<UnjudgedPair>,
}

/// One trial both sides hold, as the judge decided it.
#[derive(Serialize)]
pub(super) struct JudgedPair {
    trial_index: u32,
    #[serde(flatten)]
    decision: judge::Decision,
}

/// A pair where either trial did not end `done`, with both outcomes.
#[derive(Serialize)]
pub(super) struct UnjudgedPair {
    trial_index: u32,
    a: &'static str,
    b: &'static str,
    /// Whether each side's trial ended `done`, for the not-done counts.
    #[serde(skip)]
    done: [bool; 2],
}

/// One dimension's counts: the pairs or sets judged, and how many each verdict got.
#[derive(Default, Serialize)]
struct VerdictCounts {
    dimension: &'static str,
    pair_count: u32,
    a: u32,
    b: u32,
    tie: u32,
    unsure: u32,
}

/// A count for each side.
#[derive(Serialize)]
struct SideCounts {
    a: u32,
    b: u32,
}

impl Report {
    /// The report on `cases`, with each dimension's counts over them and each side's count of
    /// paired trials that did not end `done`.
    pub(super) fn new(cases: Vec<CaseVerdicts>) -> Self {
        let totals = count_verdicts(cases.iter().flat_map(CaseVerdicts::decisions));
        let not_done_counts = (cases.iter().flat_map(|case| &case.unjudged_pairs)).fold(
            SideCounts { a: 0, b: 0 },
            |counts, pair| SideCounts {
                a: counts.a + u32::from(!pair.done[0]),
                b: counts.b + u32::from(!pair.done[1]),
            },
        );
        Report {
            cases,
            totals,
            not_done_counts,
        }
    }
}

impl CaseVerdicts {
    /// The case `case_id` with its decisions and the pairs not judged, and each dimension's
    /// counts over the decisions.
    pub(super) fn new(
        case_id: &str,
        judged_pairs: Vec<JudgedPair>,
        variety: Option<judge::Decision>,
        unjudged_pairs: Vec<UnjudgedPair>,
    ) -> Self {
        let mut case = CaseVerdicts {
            case_id: case_id.to_string(),
            verdict_counts: Vec::new(),
            judged_pairs,
            variety,
            unjudged_pairs,
        };
        case.verdict_counts = count_verdicts(case.decisions());
        case
    }

    /// Each judged pair's decision, then the variety decision.
    fn decisions(&self) -> impl Iterator<Item = &judge::Decision> {
        (self.judged_pairs.iter().map(|pair| &pair.decision)).chain(&self.variety)
    }
}

impl JudgedPair {
    pub(super) fn new(trial_index: u32, decision: judge::Decision) -> Self {
        JudgedPair {
            trial_index,
            decision,
        }
    }
}

impl UnjudgedPair {
    pub(super) fn new(trial_index: u32, [a, b]: [&trial::Trial; 2]) -> Self {
        UnjudgedPair {
            trial_index,
            a: a.outcome.as_str(),
            b: b.outcome.as_str(),
            done: [a, b].map(|trial| matches!(trial.outcome, Outcome::Done)),
        }
    }
}

/// Each dimension's counts over `decisions`, in the judge's dimension order, leaving out a
/// dimension no decision has.
fn count_verdicts<'a>(decisions: impl Iterator<Item = &'a judge::Decision>) -> Vec<VerdictCounts> {
    let mut verdict_counts = judge::DIMENSIONS.map(|dimension| VerdictCounts {
        dimension,
        ..VerdictCounts::default()
    });
    for (dimension, verdict) in decisions.flat_map(|decision| &decision.verdicts) {
        let counts = (verdict_counts.iter_mut())
            .find(|counts| counts.dimension == *dimension)
            .expect("the judge only asks for its own dimensions");
        counts.pair_count += 1;
        *match verdict {
            Verdict::A => &mut counts.a,
            Verdict::B => &mut counts.b,
            Verdict::Tie => &mut counts.tie,
            Verdict::Unsure => &mut counts.unsure,
        } += 1;
    }
    verdict_counts
        .into_iter()
        .filter(|counts| counts.pair_count > 0)
        .collect()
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
        let case_rows = (self.cases.iter()).flat_map(|case| {
            (case.verdict_counts.iter()).map(|counts| (case.case_id.as_str(), counts))
        });
        let total_rows = self.totals.iter().map(|counts| ("total", counts));
        for (case_id, counts) in case_rows.chain(total_rows) {
            let numbers = [
                counts.pair_count,
                counts.a,
                counts.b,
                counts.tie,
                counts.unsure,
            ];
            let [pair_count, a, b, tie, unsure] = numbers.map(|count| count.to_string());
            let dimension = counts.dimension.to_string();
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
            let pairs = (case.judged_pairs.iter()).map(|pair| {
                (
                    format!("{}/{}", case.case_id, pair.trial_index),
                    &pair.decision,
                )
            });
            let variety = (case.variety.iter()).map(|decision| (case.case_id.clone(), decision));
            for (label, decision) in pairs.chain(variety) {
                for (dimension, verdict) in &decision.verdicts {
                    if matches!(verdict, Verdict::Unsure) {
                        writeln!(formatter, "unsure: {label} {dimension}")?;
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
