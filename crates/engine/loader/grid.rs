//! The `grid:` of an area file.

use spookery_protocol::{GridView, TileRectView};

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs::grid::Grid;
use crate::loader::refusal::{Diagnostics, FileText, Locator};

/// The most tiles one grid holds, so an area file cannot ask for more memory than a host has.
const TILES_CAP: u64 = 1 << 20;

/// The grid `yaml` paints. A size of no tiles or of too many is refused, and so is a rect that
/// does not fit in it.
pub(super) fn compile(file_text: &FileText, yaml: GridView) -> Result<Grid, Vec<Diagnostic>> {
    let mut diagnostics = Diagnostics::default();
    let [width, height] = yaml.size;
    let tile_count = u64::from(width) * u64::from(height);
    if tile_count == 0 || tile_count > TILES_CAP {
        diagnostics.push(file_text.refuse_at(
            "grid.size",
            Locator::Key("size:"),
            format!("grid size is {width} by {height}, which is not 1 to {TILES_CAP} tiles"),
            &format!("give the grid 1 to {TILES_CAP} tiles"),
        ));
    }
    for (index, tile_rect) in yaml.tiles.iter().enumerate() {
        let Some((message, hint)) = find_bad_rect_message(yaml.size, tile_rect) else {
            continue;
        };
        let key_path = format!("grid.tiles[{index}].rect");
        diagnostics.push(file_text.refuse_at(&key_path, Locator::Nowhere, message, hint));
    }
    diagnostics.into_result(())?;
    Ok(Grid::new(yaml))
}

/// What is wrong with the rect of `tile_rect` on a grid of `size`, and the hint.
fn find_bad_rect_message(
    size: [u16; 2],
    tile_rect: &TileRectView,
) -> Option<(String, &'static str)> {
    let [[left, top], [right, bottom]] = tile_rect.rect;
    let rect = format!("rect [[{left}, {top}], [{right}, {bottom}]]");
    if left > right || top > bottom {
        let message = format!("{rect} has its corners swapped");
        return Some((message, "write the lowest x and y first, then the highest"));
    }
    let [width, height] = size.map(i32::from);
    (left < 0 || top < 0 || right >= width || bottom >= height).then(|| {
        let message = format!("{rect} is outside the {width} by {height} grid");
        (
            message,
            "keep both corners inside grid.size, counting from 0",
        )
    })
}
