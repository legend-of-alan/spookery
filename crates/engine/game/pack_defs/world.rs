//! What the pack says about the world itself: what it starts with, how its game time runs
//! against real time, and its cycles.

use std::collections::BTreeMap;

use super::entity::{ActorId, AreaId};

pub struct Def {
    /// The flags it starts with.
    pub flag_ids: Vec<String>,
    /// The base each meter starts at, where it is not the meter's own `base`.
    pub meter_bases: BTreeMap<String, i64>,
    /// The notes the world starts with, by id.
    pub notes: BTreeMap<String, Note>,
    /// How game time runs against real time.
    pub time: Time,
    /// Each cycle's length in ticks, by its id. `cycle` conds read it.
    pub cycles: BTreeMap<String, u64>,
    /// How much higher than its own tile an actor may step.
    pub max_climb: u16,
}

impl Default for Def {
    fn default() -> Self {
        Self {
            flag_ids: Vec::new(),
            meter_bases: BTreeMap::new(),
            notes: BTreeMap::new(),
            time: Time::default(),
            cycles: BTreeMap::new(),
            max_climb: 1,
        }
    }
}

/// How game time runs against real time: how often rounds play with a player present and with
/// none, and the ticks each round writes.
pub struct Time {
    /// Whether rounds run while no player is present.
    pub idle_rounds: bool,
    pub round_every_real_seconds: u64,
    pub idle_ticks_per_round: u64,
    pub live_ticks_per_round: u64,
    /// The real time between rounds while a player is present.
    pub heartbeat_ms: u64,
    pub idle_catchup_max_rounds: u64,
    pub idle_max_ticks_per_real_hour: u64,
}

impl Default for Time {
    fn default() -> Self {
        Self {
            idle_rounds: true,
            round_every_real_seconds: 300,
            idle_ticks_per_round: 60,
            live_ticks_per_round: 1,
            heartbeat_ms: 600,
            idle_catchup_max_rounds: 12,
            idle_max_ticks_per_real_hour: 480,
        }
    }
}

/// A note the world starts with.
pub struct Note {
    /// The actors who read it wherever they are.
    pub to_ids: Vec<ActorId>,
    /// Where it lies, for anyone standing there to read.
    pub area_id: Option<AreaId>,
    /// What it says.
    pub text: String,
}
