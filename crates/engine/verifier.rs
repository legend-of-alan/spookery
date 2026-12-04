//! Verification: play the recorded rounds of a stretch of the journal again under the pack's
//! defs, and compare what they showed and changed with what the journal records.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::game::{self, Presence, Save};
use crate::pack_defs::PackDefs;
use crate::round;
use crate::round::stages::record;
use crate::store::journal;
use crate::store::journal::line;
use crate::store::save::diff;
use crate::Reason;

/// A verification to run: the lines past the last verified one, the save they start from, the defs
/// to play them under, and the line it reaches. Building one reads the journal. Running it does no
/// I/O, so it may run on any thread.
pub struct Verification {
    pub(crate) lines: Vec<line::Line>,
    pub(crate) save: Save,
    pub(crate) defs: Arc<PackDefs>,
    pub(crate) reached_ref: journal::refs::Verified,
}

impl Verification {
    /// Run the verification. It starts no thread and does no I/O.
    pub fn run(self) -> Verdict {
        Verdict {
            failure: run(&self.lines, self.save, self.defs).err(),
            reached_ref: self.reached_ref,
        }
    }
}

/// A verification that has run: the line it reaches, and what it did not reproduce, if anything.
pub struct Verdict {
    pub(crate) reached_ref: journal::refs::Verified,
    pub(crate) failure: Option<Failure>,
}

/// A recorded line or round verification did not reproduce: the line's `state_rev`, the
/// round, and what differed. It displays as the line printed for whoever runs the pack.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub state_rev: u64,
    pub round_index: Option<u64>,
    pub detail: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.round_index {
            Some(round_index) => write!(
                f,
                "verification failed: state_rev {} round {round_index}",
                self.state_rev
            )?,
            None => write!(
                f,
                "verification failed: state_rev {} change",
                self.state_rev
            )?,
        }
        write!(f, ": {}", self.detail)
    }
}

/// Play each round of `lines`, which start at `save`, again under `defs`. Each round must show
/// what its line records the hash of, and each line's rounds must change its rows. A line with no
/// rounds, a migrate's, only has its rows put in. It starts no thread and does no I/O.
pub(crate) fn run(lines: &[line::Line], save: Save, defs: Arc<PackDefs>) -> Result<(), Failure> {
    run_with(lines, save, defs, &mut |_| {})
}

/// `run`, handing each round it plays again to `on_round` with what it showed, before the line
/// keeps only the hash of it.
pub(crate) fn run_with(
    lines: &[line::Line],
    save: Save,
    defs: Arc<PackDefs>,
    on_round: &mut dyn FnMut(&line::Round),
) -> Result<(), Failure> {
    let mut instance = game::Instance::new(save, defs);
    for line in lines {
        let line::Line::Change(change) = line else {
            continue;
        };
        let fail = |round_index, detail: String| Failure {
            state_rev: change.state_rev_after,
            round_index,
            detail,
        };
        if change.rounds.is_empty() {
            let (save, defs) = instance.into_parts();
            let save =
                diff::apply(save, &change.diff).map_err(|code| fail(None, code.to_string()))?;
            instance = game::Instance::new(save, defs);
            continue;
        }
        let mut pending =
            line::Pending::new(instance.world()).map_err(|code| fail(None, code.to_string()))?;
        for recorded in &change.rounds {
            let round_index = Some(recorded.round_index);
            verify_round(&mut instance, &mut pending, recorded, on_round)
                .map_err(|detail| fail(round_index, detail))?;
        }
        let built = pending.build_change(instance.world());
        let (replayed, _) = built.map_err(|code| fail(None, code.to_string()))?;
        let keys = change.diff.rows.keys().chain(replayed.diff.rows.keys());
        let get = |key: &&String| (change.diff.rows.get(*key), replayed.diff.rows.get(*key));
        let last_round = change.rounds.last().map(|round| round.round_index);
        if let Some(detail) = find_first_diff("row", keys, get) {
            return Err(fail(last_round, detail));
        }
        let keys = change
            .diff
            .entries
            .keys()
            .chain(replayed.diff.entries.keys());
        let get = |key: &&String| {
            let render = |entries: Option<&BTreeMap<String, serde_json::Value>>| {
                entries.map(|entries| serde_json::Value::from_iter(entries.clone()))
            };
            (
                render(change.diff.entries.get(*key)),
                render(replayed.diff.entries.get(*key)),
            )
        };
        if let Some(detail) = find_first_diff("entries of", keys, get) {
            return Err(fail(last_round, detail));
        }
    }
    Ok(())
}

/// Play `recorded` again on `instance`, add it to `pending`, and compare the hash of what it
/// showed. `Err` says what differed.
fn verify_round(
    instance: &mut game::Instance,
    pending: &mut line::Pending,
    recorded: &line::Round,
    on_round: &mut dyn FnMut(&line::Round),
) -> Result<(), String> {
    let (defs, mut world) = instance.split_mut();
    if world.round_index + 1 != recorded.round_index {
        return Err("round_index differed".to_string());
    }
    let presence = Presence {
        players: recorded.presence_players,
        actors_present: recorded.actors_present.clone(),
    };
    let last_round_at = &recorded.last_round_at;
    let (mut effect_count, mut refusal_count) = (0, 0);
    let played = round::play(
        defs,
        &mut world,
        &presence,
        last_round_at,
        &recorded.intents,
        |round, time, queue| {
            let replayed = record::take(round, time, queue, recorded.fast_forward);
            (effect_count, refusal_count) = (replayed.effects.len(), replayed.refused.len());
            on_round(&replayed);
            pending.push(&mut round.world, replayed)
        },
    );
    played.map_err(|code: Reason| code.to_string())?;
    let replayed = pending.rounds().last().expect("the round joined the line");
    let shown_hash = replayed.shown_hash.clone();
    if shown_hash == recorded.shown_hash {
        return Ok(());
    }
    let render = |shown: &str| {
        if shown.is_empty() {
            "nothing".to_string()
        } else {
            shown.to_string()
        }
    };
    Err(format!(
        "what it showed differed: recorded {} replayed {} ({} effects, {} refused)",
        render(&recorded.shown_hash),
        render(&shown_hash),
        effect_count,
        refusal_count,
    ))
}

/// The first of `keys` whose recorded and replayed values, as `get` gives them, differ, said as
/// the detail of a failure.
fn find_first_diff<K: std::fmt::Display, V: PartialEq + ToString>(
    label: &str,
    keys: impl IntoIterator<Item = K>,
    get: impl Fn(&K) -> (Option<V>, Option<V>),
) -> Option<String> {
    let render = |value: &Option<V>| value.as_ref().map_or_else(|| "none".into(), V::to_string);
    keys.into_iter().find_map(|key| {
        let (recorded, replayed) = get(&key);
        (recorded != replayed).then(|| {
            format!(
                "{label} {key} differed: recorded {} replayed {}",
                render(&recorded),
                render(&replayed)
            )
        })
    })
}
