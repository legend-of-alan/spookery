//! Round budgets.

use std::collections::BTreeMap;

#[derive(Debug)]
pub struct Budget {
    pub max_intents_applied: u64,
    pub max_npcs_acting: u64,
    pub max_effects_per_intent: u64,
    pub max_state_keys_mutated: u64,
    pub max_memory_writes: u64,
    pub idle_acts_per_window: u64,
    /// Ticks in one idle act window. `idle_acts_per_window` resets when a window ends.
    pub idle_act_window_ticks: u64,
    pub live_acts_per_window: u64,
    /// Ticks in one live act window. `live_acts_per_window` resets when a window ends.
    pub live_act_window_ticks: u64,
    /// Each cycle's length in ticks, by its id. `cycle` conds read it.
    pub cycles: BTreeMap<String, u64>,
    pub round_every_real_seconds: u64,
    /// Whether rounds run while no player is present.
    pub idle_rounds: bool,
    pub idle_ticks_per_round: u64,
    pub live_ticks_per_round: u64,
    pub idle_catchup_max_rounds: u64,
    pub idle_max_ticks_per_real_hour: u64,
    pub max_fastforward_rounds: u64,
    /// Passes of change rules after one action lands. The next pass logs `trigger_depth` and
    /// does not run.
    pub max_trigger_depth: u64,
}
