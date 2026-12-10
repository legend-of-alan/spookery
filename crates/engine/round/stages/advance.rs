//! Move world time forward.

use crate::game::ecs;
use crate::game::entity::component::WindowCount;
use crate::game::pack_defs;
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::rules::habits;
use crate::Reason;

/// Where the round stands: its index and the ticks it spans.
pub(crate) struct Time {
    pub round_index: u64,
    pub world_time_before: u64,
    pub world_time_after: u64,
}

pub(crate) fn run(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    presence: &Presence,
    timestamp_utc: &str,
) -> Result<Time, Reason> {
    let round_index = world.round_index + 1;
    let world_before = world.world_time;
    let ticks = choose_round_ticks(presence.players, &defs.world.time);
    let world_after = world_before.saturating_add(ticks);
    let windows = [
        (WindowCount::Idle, habits::IDLE_ACT_WINDOW_TICKS),
        (WindowCount::Live, habits::LIVE_ACT_WINDOW_TICKS),
    ];
    world.set_round(round_index, timestamp_utc);
    world.set_world_time(world_after);
    world.expire_modifiers(world_after)?;
    for (window, ticks) in windows {
        if world_before / ticks != world_after / ticks {
            world.reset_window_count(window)?;
        }
    }
    Ok(Time {
        round_index,
        world_time_before: world_before,
        world_time_after: world_after,
    })
}

fn choose_round_ticks(players: u32, time: &pack_defs::world::Time) -> u64 {
    if players > 0 {
        time.live_ticks_per_round
    } else {
        time.idle_ticks_per_round
    }
}
