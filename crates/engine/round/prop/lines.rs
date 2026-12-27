//! The scenario these properties check:
//!
//! ```gherkin
//! Feature: Distance and a clear line read the same from both ends
//!
//!   Scenario: Two tiles at one elevation on a random grid
//!     Given a grid with random elevations and random tiles that block sight or projectiles
//!     When the distance and the clear line between two tiles at one elevation are read from both
//!       ends
//!     Then both ends read the same distance and the same clear line
//! ```
//!
//! Deterministic in CI: 64 cases, seed `0x0018_0018`, no failure file.

use crate::game::pack_defs::grid::{Grid, Position};
use crate::rules::spatial::{compute_distance, is_line_clear};
use proptest::prelude::*;
use proptest::sample::select;
use spookery_protocol::{CollisionLayer, GridView, TileRectView};

use super::support::build_runner_config;

const SIDE: i32 = 8;

fn pick_position() -> impl Strategy<Value = Position> {
    (0..SIDE, 0..SIDE).prop_map(|(x, y)| [x, y])
}

fn pick_tile() -> impl Strategy<Value = TileRectView> {
    let layers = vec![
        vec![],
        vec![CollisionLayer::Sight],
        vec![CollisionLayer::Projectiles],
    ];
    (pick_position(), -1i16..=3, select(layers)).prop_map(|(position, elevation, layers)| {
        TileRectView {
            rect: [position, position],
            elevation,
            collision_layers: layers,
            tags: Vec::new(),
        }
    })
}

proptest! {
    #![proptest_config(build_runner_config())]

    #[test]
    fn distance_and_a_clear_line_read_the_same_from_both_ends(
        mut tiles in prop::collection::vec(pick_tile(), 0..24),
        (from, to) in (pick_position(), pick_position()),
        elevation in -1i16..=3,
        layer in select(vec![CollisionLayer::Sight, CollisionLayer::Projectiles]),
    ) {
        tiles.extend([from, to].map(|end| TileRectView {
            rect: [end, end],
            elevation,
            collision_layers: Vec::new(),
            tags: Vec::new(),
        }));
        let grid = Grid::new(GridView { size: [SIDE as u16; 2], tiles });
        prop_assert_eq!(compute_distance(from, to), compute_distance(to, from));
        prop_assert_eq!(
            is_line_clear(&grid, from, to, layer),
            is_line_clear(&grid, to, from, layer)
        );
    }
}
