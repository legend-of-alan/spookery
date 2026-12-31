#[path = "steps/changes.rs"]
mod changes;
#[path = "steps/commit.rs"]
mod commit;
#[path = "steps/exit_locks.rs"]
mod exit_locks;
#[path = "steps/habit_scores.rs"]
mod habit_scores;
#[path = "steps/habits.rs"]
mod habits;
#[path = "steps/map.rs"]
mod map;
#[path = "steps/pack_copy.rs"]
mod pack_copy;
#[path = "steps/pc_verbs.rs"]
mod pc_verbs;
#[path = "steps/perceive.rs"]
mod perceive;
#[path = "steps/query.rs"]
mod query;
#[path = "steps/read_lock.rs"]
mod read_lock;
#[path = "steps/rolls.rs"]
mod rolls;
#[path = "steps/rounds.rs"]
mod rounds;

use std::path::{Path, PathBuf};

use cucumber::writer::Stats;
use cucumber::World as _;

#[derive(Debug, Default, cucumber::World)]
pub struct World {
    pub pack: Option<PathBuf>,
    /// Packs a scenario copies besides `pack`, removed with it.
    pub copies: Vec<PathBuf>,
    /// Each verb the scenario's rounds refused, as `actor CODE` joined by commas.
    pub refusals: String,
    /// The save text as it stood before the scenario's When steps.
    pub save_before: String,
    /// What status printed, or the state_rev verify reached.
    pub reader_text: String,
    /// Harbormouse's exert roll in each run of the same round: its dice line and total.
    pub exert_rolls: Vec<(String, i64)>,
    /// Each strike roll the round reported, with the id of the actor who struck.
    pub strike_rolls: Vec<(String, spookery_protocol::Roll)>,
    /// The error of the round that failed to commit, if one did.
    pub round_error: Option<String>,
    /// The meters an actor's view showed, one `id: value` line each.
    pub perceived_meters: String,
    /// The success_at of each roll Rowan made in the round.
    pub rowan_success_ats: Vec<i64>,
    /// How many rolls Rowan made in the round.
    pub rowan_roll_count: usize,
    /// How many flags Rowan holds after the round.
    pub rowan_flag_count: usize,
    /// Each file in the pack, by its path from the pack, with its bytes, before the When steps.
    pub pack_files_before: Vec<(PathBuf, Vec<u8>)>,
    /// Why the engine refused the scenario's perceive, if it did.
    pub perceive_refusal: Option<spookery_engine::Reason>,
    /// Why the engine refused the GM's queue, if it did.
    pub gm_queue_refusal: Option<spookery_engine::Reason>,
    /// Each mark Rowan played at Mira and what its round left.
    pub mark_rounds: Vec<rolls::MarkRound>,
    pub summary_lines: Vec<String>,
    /// The flags Mira held after each run from each seed, the runs of a seed together.
    pub flags_by_seed: Vec<Vec<String>>,
    /// The habit each of those runs told of as chosen, and the flags Mira held after it.
    pub chosen_and_ran: Vec<(Option<String>, String)>,
    /// Each NPC decision the scenario's rounds told of, as `actor area reason`, then each top
    /// habit and its score.
    pub npc_decisions: Vec<String>,
    /// Whether the last round said that habits did all it did.
    pub is_engine_habits_only: bool,
    pub writer: Option<Writer>,
    pub lock_clone: Option<std::fs::File>,
}

/// The session a scenario holds open as the pack's writer. It owns the pack lock.
pub struct Writer {
    pub session: spookery_engine::Session,
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Writer")
    }
}

impl World {
    pub fn pack(&self) -> &Path {
        self.pack
            .as_deref()
            .unwrap_or_else(|| panic!("no docks session"))
    }
}

/// Rowan is the one present player.
pub fn build_rowan_presence() -> spookery_engine::Presence {
    spookery_engine::Presence {
        players: 1,
        actors_present: vec!["rowan".into()],
    }
}

#[tokio::main]
async fn main() {
    let failed = World::cucumber()
        .max_concurrent_scenarios(1)
        .fail_on_skipped()
        .after(|_, _, _, _, world| {
            let packs = world.map_or_else(Vec::new, |w| {
                w.writer = None;
                w.lock_clone = None;
                w.pack
                    .take()
                    .into_iter()
                    .chain(w.copies.drain(..))
                    .collect()
            });
            for pack in packs {
                let _ = std::fs::remove_dir_all(pack);
            }
            Box::pin(async {})
        })
        .run("tests/features")
        .await
        .execution_has_failed();
    if failed {
        std::process::exit(1);
    }
}
