//! An area's tiles: each one's elevation, what it blocks and the tags a rule reads.

use std::collections::BTreeMap;
use std::sync::Arc;

use spookery_protocol::{CollisionLayer, GridView};

/// The words a refusal puts between an item and the tile it is listed twice on. The diagnostic for
/// a YAML error finds the refusal by them.
pub(crate) const LISTED_TWICE_TEXT: &str = "is listed twice on tile";

/// A tile's `x` and `y`. `x` grows east and `y` grows south.
pub type Position = [i32; 2];

/// How many of each item lie on an area's floor, by the tile they lie on and the item's id.
pub(crate) type FloorItemCounts = BTreeMap<(Position, String), u32>;

/// Every tile of one area, the only owner of their elevations and collision layers.
pub struct Grid {
    /// The size and the rects as the area file writes them, which the asset index ships.
    view: GridView,
    /// Row by row from `[0, 0]`, `width * height` of them.
    tiles: Vec<Tile>,
}

#[derive(Clone, Default)]
pub struct Tile {
    pub elevation: i16,
    /// The `CollisionLayer`s it blocks, one bit each.
    collision_layer_bits: u8,
    /// Words of the pack's own, which the `tile_tag` cond reads. Every tile of a rect shares them.
    pub tags: Arc<[String]>,
}

impl Tile {
    pub fn blocks(&self, layer: CollisionLayer) -> bool {
        self.collision_layer_bits & layer as u8 != 0
    }
}

impl Grid {
    /// The dense grid `view` paints: tiles that block nothing at elevation 0, then each
    /// rect in order. Its rects are inside its size.
    pub(crate) fn new(view: GridView) -> Self {
        let [width, height] = view.size.map(usize::from);
        let mut tiles = vec![Tile::default(); width * height];
        for tile_rect in &view.tiles {
            let tile = Tile {
                elevation: tile_rect.elevation,
                collision_layer_bits: (tile_rect.collision_layers.iter())
                    .fold(0, |layers, layer| layers | *layer as u8),
                tags: tile_rect.tags.as_slice().into(),
            };
            let [[left, top], [right, bottom]] = tile_rect
                .rect
                .map(|corner| corner.map(|axis| axis as usize));
            for y in top..=bottom {
                tiles[y * width + left..=y * width + right].fill(tile.clone());
            }
        }
        Self { view, tiles }
    }

    /// The size and the rects as the area file writes them.
    pub fn view(&self) -> &GridView {
        &self.view
    }

    /// The tile at `position`, `None` out of bounds.
    pub fn get(&self, position: Position) -> Option<&Tile> {
        let [width, height] = self.view.size.map(usize::from);
        let [x, y] = [
            usize::try_from(position[0]).ok()?,
            usize::try_from(position[1]).ok()?,
        ];
        if x >= width || y >= height {
            return None;
        }
        self.tiles.get(y * width + x)
    }

    /// Whether an actor may stand at `position`: in bounds and not blocking `movement`.
    pub fn is_walkable(&self, position: Position) -> bool {
        (self.get(position)).is_some_and(|tile| !tile.blocks(CollisionLayer::Movement))
    }

    /// Every position in bounds, by `y` and then `x`.
    pub(crate) fn list_positions(&self) -> impl Iterator<Item = Position> {
        let [width, height] = self.view.size.map(i32::from);
        (0..height).flat_map(move |y| (0..width).map(move |x| [x, y]))
    }
}
