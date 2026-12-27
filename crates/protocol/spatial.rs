//! The grids of the asset index, and where an actor stands and faces.

use serde::{Deserialize, Serialize};

/// The way an actor faces on its area's grid, sent from the host to a client. `n` is toward
/// smaller `y` and `e` toward larger `x`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Rotation {
    N,
    Ne,
    E,
    Se,
    #[default]
    S,
    Sw,
    W,
    Nw,
}

/// What a tile blocks. A `TileRectView` lists them, and the host decides what they stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum CollisionLayer {
    Movement = 1,
    Sight = 2,
    Projectiles = 4,
}

/// An area's grid as its file paints it, in the asset index the host serves to a client. A tile
/// no rect covers blocks nothing and is at elevation 0, and a later rect replaces an earlier one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GridView {
    /// Width and height in tiles.
    pub size: [u16; 2],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tiles: Vec<TileRectView>,
}

/// One painted rect of a `GridView`, sent from the host to a client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TileRectView {
    /// The lowest and the highest corner, `[[x, y], [x, y]]`, both inside the rect.
    pub rect: [[i32; 2]; 2],
    #[serde(default)]
    pub elevation: i16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collision_layers: Vec<CollisionLayer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// An actor standing in an area, in an `ActorView` or an `AreaView`, sent from the host to a
/// client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AreaActor {
    pub id: String,
    pub name: String,
    /// Its tile's `x`, `y` and elevation.
    pub position: [i32; 3],
    pub rotation: Rotation,
}
