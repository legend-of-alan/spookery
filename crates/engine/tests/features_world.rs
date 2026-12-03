#[path = "steps/changes.rs"]
mod changes;
#[path = "steps/doors.rs"]
mod doors;
#[path = "steps/habits.rs"]
mod habits;
#[path = "steps/map.rs"]
mod map;
#[path = "steps/pack_copy.rs"]
mod pack_copy;
#[path = "steps/pc_verbs.rs"]
mod pc_verbs;
#[path = "steps/read_lock.rs"]
mod read_lock;
#[path = "steps/rolls.rs"]
mod rolls;
#[path = "steps/round_play.rs"]
mod round_play;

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
    /// What status printed.
    pub status_text: String,
    /// Harbormouse's exert roll in each play of the same round: its dice line and total.
    pub exert_rolls: Vec<(String, i64)>,
    /// Each strike roll the round reported, with the id of the actor who struck.
    pub strike_rolls: Vec<(String, spookery_protocol::Roll)>,
    /// The error of the round that failed to play, if one did.
    pub round_error: Option<String>,
    /// The meters an actor's view showed, one `id: value` line each.
    pub perceived_meters: String,
    /// The success_at of each roll Rowan made in the round.
    pub rowan_roll_bars: Vec<i64>,
    /// How many rolls Rowan made in the round.
    pub rowan_roll_count: usize,
    /// How many flags Rowan holds after the round.
    pub rowan_flag_count: usize,
    /// The lamp oil the shop holds after the last round a step played.
    pub shop_lamp_oil: u32,
    /// Each file in the pack, by its path from the pack, with its bytes, before the When steps.
    pub pack_files_before: Vec<(PathBuf, Vec<u8>)>,
    /// Why the engine refused the scenario's perceive, if it did.
    pub perceive_refusal: Option<spookery_engine::Reason>,
    /// Each mark Rowan played at Mira and what its round left.
    pub mark_plays: Vec<MarkPlay>,
    pub summary_lines: Vec<String>,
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

/// One round in which Rowan marks Mira: the shape of the mark rule, and what the round left.
#[derive(Debug)]
pub struct MarkPlay {
    /// Whether the rule flags through `success:` and `miss:` lists rather than its `do:` list.
    pub outcome_lists: bool,
    pub success_at: i64,
    /// The flags Mira holds after the round.
    pub mira_flags: Vec<String>,
    /// The world time after the round.
    pub world_time: u64,
}

impl World {
    pub fn pack(&self) -> &Path {
        self.pack
            .as_deref()
            .unwrap_or_else(|| panic!("no docks table"))
    }
}

/// Rowan is the one present player.
pub fn build_rowan_presence() -> spookery_engine::Presence {
    spookery_engine::Presence {
        players: 1,
        actors_present: vec!["rowan".into()],
    }
}

/// The first word of `line`, and the rest of it when there is any.
pub fn split_line(line: &str) -> (&str, Option<&str>) {
    line.split_once(' ')
        .map_or((line, None), |(head, rest)| (head, Some(rest)))
}

/// The id of the cast member or place in `defs` whose name is `text`; any other text, such as
/// an id or an exit address, as written.
pub fn resolve_id(defs: &spookery_engine::testing::PackDefs, text: &str) -> String {
    let cast = defs.cast.keys().map(spookery_engine::ActorId::as_str);
    let mut ids = cast.chain(defs.places.keys().map(spookery_engine::PlaceId::as_str));
    let named = ids.find(|id| defs.get_name(id) == Some(text));
    named.unwrap_or(text).to_string()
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
