//! The scenario this property checks:
//!
//! ```gherkin
//! Feature: A walk stays on open area_positions
//!
//!   Scenario: Three players step and travel at random
//!     Given the docks pack with a player in every seat and the mill lane open
//!     When each player queues a random step or a random exit in each round
//!     Then no two actors share a tile, and nobody stands on a tile that blocks movement
//!     And a step goes one tile, and up by no more than `max_climb`
//!     And verification plays every round again to the same save
//! ```
//!
//! Deterministic in CI: 64 cases, seed `0x0018_0018`, no failure file.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::test_runner::{TestCaseError, TestRunner};

use super::support::{build_runner_config, set_line_rounds, verify_every_round, TempPack};
use crate::game::pack_defs::entity::{ActorId, AreaId};
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::PackDefs;
use crate::game::Presence;
use crate::rules::spatial::{compute_distance, get_area_position};
use crate::session::Session;
use crate::startup;
use crate::testing::{self, copy_pack};

/// One player's move in a round: a step by an offset, or the area's exit at an index.
#[derive(Clone, Debug)]
enum PlayerMove {
    Step([i32; 2]),
    Travel(usize),
}

#[test]
fn a_random_walk_stays_on_open_tiles_and_plays_again() {
    let mut runner = TestRunner::new(build_runner_config());
    let pick_player_move = prop_oneof![
        3 => (-1i32..=1, -1i32..=1).prop_map(|(x, y)| PlayerMove::Step([x, y])),
        2 => (0usize..4).prop_map(PlayerMove::Travel),
    ];
    let (step_count, travel_count) = (Cell::new(0), Cell::new(0));
    let rounds = prop::collection::vec(prop::collection::vec(pick_player_move, 3), 1..10);
    runner
        .run(&rounds, |rounds| {
            let pack = TempPack(copy_pack("docks", "walk"));
            set_line_rounds(&pack.0, 3, 4).map_err(TestCaseError::fail)?;
            testing::edit_save(&pack.0, |writer| {
                for flag_id in ["passage", "chocked"] {
                    let world_id = crate::game::pack_defs::entity::Id::World;
                    let mut flags = writer.get_mut::<crate::component::Flag>(&world_id);
                    flags.set(flag_id, true).unwrap();
                }
            });
            let (steps, travels) = walk(&pack.0, &rounds)?;
            step_count.set(step_count.get() + steps);
            travel_count.set(travel_count.get() + travels);
            verify_every_round(&pack.0, rounds.len()).map(drop)
        })
        .unwrap_or_else(|err| panic!("walk property failed: {err}"));
    assert!(step_count.get() > 0, "no player stepped");
    assert!(travel_count.get() > 0, "no player travelled");
}

/// Plays `rounds` and returns how many steps and how many travels landed.
fn walk(
    pack: &std::path::Path,
    rounds: &[Vec<PlayerMove>],
) -> Result<(usize, usize), TestCaseError> {
    let lock = crate::lock::take(pack).unwrap();
    let mut session = startup::resume(pack, lock).unwrap();
    let pc_ids: Vec<ActorId> = session.list_pcs().cloned().collect();
    let presence = Presence {
        players: pc_ids.len() as u32,
        actors_present: pc_ids.clone(),
    };
    let mut area_positions = list_area_positions(&session);
    let (mut steps, mut travels) = (0, 0);
    for player_moves in rounds {
        for (pc_id, player_move) in pc_ids.iter().zip(player_moves) {
            let (area_id, [x, y]) = area_positions[pc_id].clone();
            let (verb_id, token) = match player_move {
                PlayerMove::Step([dx, dy]) => ("move", format!("{},{}", x + dx, y + dy)),
                PlayerMove::Travel(index) => {
                    let exits = &session.defs().areas[&area_id].exits;
                    ("travel", exits[index % exits.len()].id.clone())
                }
            };
            let _ = session.queue_player_verb(&presence, pc_id, verb_id, Some(&token));
        }
        session.commit_round(&presence).unwrap();
        let after = list_area_positions(&session);
        check_area_positions(session.defs(), &area_positions, &after)?;
        for (actor_id, (area_id, position)) in &after {
            let (last_area_id, last_position) = &area_positions[actor_id];
            travels += usize::from(last_area_id != area_id);
            steps += usize::from(last_area_id == area_id && last_position != position);
        }
        area_positions = after;
    }
    prop_assert!(startup::close(&mut session).unwrap().is_none());
    Ok((steps, travels))
}

type AreaPositions = BTreeMap<ActorId, (AreaId, Position)>;

fn list_area_positions(session: &Session) -> AreaPositions {
    let world = session.world();
    let actor_ids = world.list_actor_area_ids().map(|(actor_id, _)| actor_id);
    let mut area_positions = AreaPositions::new();
    for actor_id in actor_ids {
        let (area_id, position) =
            get_area_position(world, actor_id).expect("every actor has a tile");
        area_positions.insert(actor_id.clone(), (area_id.clone(), position));
    }
    area_positions
}

fn check_area_positions(
    defs: &PackDefs,
    before: &AreaPositions,
    after: &AreaPositions,
) -> Result<(), TestCaseError> {
    let distinct: BTreeSet<_> = after.values().collect();
    prop_assert_eq!(
        distinct.len(),
        after.len(),
        "two actors share a tile: {:?}",
        after
    );
    for (actor_id, (area_id, position)) in after {
        let grid = &defs.areas[area_id].grid;
        prop_assert!(
            grid.is_walkable(*position),
            "{} stands on {:?}",
            actor_id,
            position
        );
        let (last_area_id, last_position) = &before[actor_id];
        if last_area_id != area_id {
            continue;
        }
        prop_assert!(compute_distance(*last_position, *position) <= 1);
        let climb =
            grid.get(*position).unwrap().elevation - grid.get(*last_position).unwrap().elevation;
        prop_assert!(
            climb <= defs.world.max_climb as i16,
            "{} climbed {}",
            actor_id,
            climb
        );
    }
    Ok(())
}
