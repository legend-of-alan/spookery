//! Play a cell's rounds, time each `Session::play`, and check each round played its shape.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use spookery_engine::roll::Report;
use spookery_engine::round::Output;
use spookery_engine::{testing, Presence, Reason};
use spookery_protocol::QueueArgs;

use crate::args::{Cell, Mode, Shape};
use crate::pack;

/// The NPCs that queue `wait`, in turn.
const WAITERS: [&str; 4] = ["aldric", "bram", "briar", "mira"];

/// Who strikes whom, in turn. Each pair shares a place.
const STRIKES: [(&str, &str); 4] = [
    ("rowan", "aldric"),
    ("aldric", "rowan"),
    ("harbormouse", "briar"),
    ("briar", "harbormouse"),
];

/// Play `cell` `samples` times, each on a fresh pack, and return each sample's per-round times.
/// `Err` names the first round that played differently from its shape.
pub(crate) fn time_cell(cell: &Cell, samples: usize) -> Result<Vec<Vec<Duration>>, String> {
    (0..samples).map(|_| time_sample(cell)).collect()
}

fn time_sample(cell: &Cell) -> Result<Vec<Duration>, String> {
    let pack = pack::build(cell);
    let mut session = testing::resume(&pack);
    let state_before = list_state_files(&pack);
    let mut times = Vec::new();
    for round_number in 1..=cell.rounds {
        for queued in list_intents(cell, round_number) {
            let queued =
                session.queue_gm_intent(&Presence::default(), queued, || Err(Reason::Schema));
            queued.map_err(|reason| format!("{cell:?} round {round_number} queue: {reason}"))?;
        }
        let started = Instant::now();
        let played = session.play(&Presence::default());
        times.push(started.elapsed());
        let output = played.map_err(|reason| format!("{cell:?} round {round_number}: {reason}"))?;
        check_output(cell, round_number, &output)
            .map_err(|problem| format!("{cell:?} round {round_number}: {problem}"))?;
    }
    if cell.mode == Mode::Pending && list_state_files(&pack) != state_before {
        return Err(format!(
            "{cell:?}: a file under state/ changed in pending mode"
        ));
    }
    drop(session);
    fs::remove_dir_all(&pack).map_err(|err| format!("remove {}: {err}", pack.display()))?;
    Ok(times)
}

/// The GM's intents for one round of `cell`, each with an id of its own.
fn list_intents(cell: &Cell, round_number: u32) -> Vec<QueueArgs> {
    let build = |n: usize, actor_id: &str, verb_id: &str, target: Option<&str>| QueueArgs {
        id: Some(format!("bench-{round_number}-{n}")),
        round_index: None,
        actor_id: Some(actor_id.to_string()),
        verb_id: Some(verb_id.to_string()),
        target: target.map(str::to_string),
        message_to: None,
        rationale_code: "bench".to_string(),
    };
    (0..cell.intents)
        .map(|n| match cell.shape {
            Shape::Quiet | Shape::Simple => build(n, WAITERS[n % WAITERS.len()], "wait", None),
            Shape::Rolls => {
                let (striker, struck) = STRIKES[n % STRIKES.len()];
                build(n, striker, "strike", Some(struck))
            }
            Shape::Cascade if n == 0 => build(n, "bram", "travel", Some("docks_shop.docks_street")),
            Shape::Cascade => build(n, WAITERS[n % WAITERS.len()], "wait", None),
            Shape::Refused => build(n, "rowan", "overreach", None),
        })
        .collect()
}

/// `Err` when the round did not do its shape's work on every intent, or did not commit as its
/// mode says.
fn check_output(cell: &Cell, round_number: u32, output: &Output) -> Result<(), String> {
    let rolled = output
        .reports
        .iter()
        .filter(|report| matches!(report, Report::Rolled { .. }));
    let refused: Vec<Reason> = (output.reports.iter())
        .filter_map(|report| match report {
            Report::Refused { refusal, .. } => Some(refusal.code),
            Report::Rolled { .. } => None,
        })
        .collect();
    let expected_refused = match cell.shape {
        Shape::Refused => vec![Reason::OutOfRange; cell.intents],
        _ => Vec::new(),
    };
    if refused != expected_refused {
        return Err(format!("refused {refused:?}"));
    }
    if cell.shape == Shape::Rolls && rolled.count() != cell.intents {
        return Err(format!("rolled {:?}", output.reports));
    }
    if cell.shape == Shape::Cascade && round_number > 1 {
        let changed = |flag_id: &str| {
            let key = format!("place_flag docks_street {flag_id}");
            output.changed_keys.contains(&key)
        };
        if !["a", "b", "c"].into_iter().all(changed) {
            return Err(format!("the street changed {:?}", output.changed_keys));
        }
    }
    let wrote_journal =
        (output.commit.as_ref()).is_some_and(|commit| commit.journal_path.is_some());
    if wrote_journal != (cell.mode == Mode::Disk) {
        return Err(format!("wrote its journal line: {wrote_journal}"));
    }
    Ok(())
}

/// Every file under the pack's `state/`, with its length and when it last changed.
fn list_state_files(pack: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut files = Vec::new();
    let mut dirs = vec![pack.join("state")];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir)
            .expect("state/ reads")
            .map(|entry| entry.expect("entry"))
        {
            let metadata = entry.metadata().expect("metadata reads");
            if metadata.is_dir() {
                dirs.push(entry.path());
            } else {
                let modified = metadata.modified().expect("mtime reads");
                files.push((entry.path(), metadata.len(), modified));
            }
        }
    }
    files.sort();
    files
}
