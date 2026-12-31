//! Commit a workload's rounds, time each `Session::commit_round`, and check each round has its shape.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use spookery_engine::roll::Report;
use spookery_engine::{round, testing, Presence, Reason};
use spookery_protocol::QueueArgs;

use crate::pack;
use crate::workload::{Mode, Shape, Workload};

/// The NPCs that queue `wait`, in turn. Bram is not one, so his travel is his only intent.
const WAITERS: [&str; 3] = ["aldric", "briar", "mira"];

/// Who strikes whom, in turn. Each pair shares an area.
const STRIKES: [(&str, &str); 4] = [
    ("rowan", "aldric"),
    ("aldric", "rowan"),
    ("harbormouse", "briar"),
    ("briar", "harbormouse"),
];

/// Commit `workload` `sample_count` times, each on a fresh pack, and return each sample's per-round
/// times. Panics, naming the workload and round, when a round commits differently from its shape,
/// and leaves that sample's pack under the temp dir.
pub(crate) fn time_workload(workload: &Workload, sample_count: usize) -> Vec<Vec<Duration>> {
    (0..sample_count).map(|_| time_sample(workload)).collect()
}

fn time_sample(workload: &Workload) -> Vec<Duration> {
    let pack_dir = pack::build(workload);
    let mut session = testing::resume(&pack_dir);
    let state_before = list_state_files(&pack_dir);
    let presence = match workload.shape {
        Shape::Habits => Presence {
            players: 1,
            actors_present: vec!["rowan".into()],
        },
        _ => Presence::default(),
    };
    let mut times = Vec::new();
    for round_number in 1..=workload.rounds {
        let round_label = || format!("{} round {round_number}", workload.render_flags());
        for intent in build_intents(workload, round_number) {
            let queue_result =
                session.queue_gm_intent(&Presence::default(), intent, || Err(Reason::Schema));
            queue_result.unwrap_or_else(|reason| panic!("{} queue: {reason}", round_label()));
        }
        let start = Instant::now();
        let commit_result = session.commit_round(&presence);
        times.push(start.elapsed());
        let output = commit_result.unwrap_or_else(|reason| panic!("{}: {reason}", round_label()));
        check_output(workload, round_number, &output)
            .unwrap_or_else(|problem| panic!("{}: {problem}", round_label()));
    }
    if workload.mode == Mode::Pending {
        let state_after = list_state_files(&pack_dir);
        assert_eq!(
            state_after,
            state_before,
            "{}: state/ changed in pending mode",
            workload.render_flags()
        );
    }
    drop(session);
    fs::remove_dir_all(&pack_dir).expect("the copied pack is removed");
    times
}

/// The GM's intents for one round of `workload`, each with an id of its own.
fn build_intents(workload: &Workload, round_number: u32) -> Vec<QueueArgs> {
    let build = |n: usize, actor_id: &str, verb_id: &str, target: Option<&str>| QueueArgs {
        id: Some(format!("bench-{round_number}-{n}")),
        round_index: None,
        actor_id: Some(actor_id.to_string()),
        verb_id: Some(verb_id.to_string()),
        target: target.map(str::to_string),
        message_to: None,
        hold_ticks: None,
        rationale_code: "bench".to_string(),
    };
    (0..workload.intents)
        .map(|n| match workload.shape {
            Shape::Quiet | Shape::Habits | Shape::Simple => {
                build(n, WAITERS[n % WAITERS.len()], "wait", None)
            }
            Shape::Rolls => {
                let (striker, struck) = STRIKES[n % STRIKES.len()];
                build(n, striker, "strike", Some(struck))
            }
            Shape::Cascade if n == 0 => {
                let is_on_street = round_number % 2 == 1;
                let exit_id = if is_on_street {
                    "docks_street.docks_shop"
                } else {
                    "docks_shop.docks_street"
                };
                build(n, "bram", "travel", Some(exit_id))
            }
            Shape::Cascade => build(n, WAITERS[n % WAITERS.len()], "wait", None),
            Shape::Refused => build(n, "rowan", "overreach", None),
        })
        .collect()
}

/// `Err` when the round did not do its shape's work on every intent, or in `disk` mode did not
/// write its journal line.
fn check_output(
    workload: &Workload,
    round_number: u32,
    output: &round::Output,
) -> Result<(), String> {
    let refusal_codes: Vec<Reason> = output
        .reports
        .iter()
        .filter_map(|report| match report {
            Report::Refused { refusal, .. } => Some(refusal.code),
            Report::Rolled { .. } => None,
        })
        .collect();
    let expected_codes = match workload.shape {
        Shape::Refused => vec![Reason::OutOfRange; workload.intents],
        _ => Vec::new(),
    };
    if refusal_codes != expected_codes {
        return Err(format!("refused {refusal_codes:?}"));
    }
    if workload.shape == Shape::Rolls {
        let rolled = output
            .reports
            .iter()
            .filter(|report| matches!(report, Report::Rolled { .. }));
        if rolled.count() != workload.intents {
            return Err(format!("rolled {:?}", output.reports));
        }
    }
    if workload.shape == Shape::Cascade && round_number > 1 {
        let is_changed = |flag_id: &str| {
            let key = format!("area_flag docks_street {flag_id}");
            output.changed_keys.contains(&key)
        };
        if !["a", "b", "c"].into_iter().all(is_changed) {
            return Err(format!("the street changed {:?}", output.changed_keys));
        }
    }
    let commit = output.commit.as_ref();
    let wrote_journal = commit.is_some_and(|commit| commit.journal_path.is_some());
    if workload.mode == Mode::Disk && !wrote_journal {
        return Err("did not write its journal line".to_string());
    }
    Ok(())
}

/// Every file under the pack's `state/`, with its length and when it last changed.
fn list_state_files(pack_dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut files = Vec::new();
    let mut dirs = vec![pack_dir.join("state")];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).expect("state/ reads") {
            let entry = entry.expect("the entry reads");
            let metadata = entry.metadata().expect("its metadata reads");
            if metadata.is_dir() {
                dirs.push(entry.path());
            } else {
                let modified = metadata.modified().expect("its mtime reads");
                files.push((entry.path(), metadata.len(), modified));
            }
        }
    }
    files.sort();
    files
}
