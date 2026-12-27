//! What the pack says about one way out of an area.

use spookery_protocol::Rotation;

use super::cond::Cond;
use super::entity::AreaId;
use super::grid::Position;

pub struct Def {
    /// The pack's `id`, or `<area>.<to_area>` when it leaves it out. Each of an area's exits has
    /// its own.
    pub id: String,
    /// What a player reads for it, the name of the area it goes to when left out.
    pub name: Option<String>,
    /// Where an actor stands to take it.
    pub position: Position,
    pub to_area_id: AreaId,
    /// Where an actor who takes it arrives.
    pub to_position: Position,
    /// The way they face there. Left out, they keep facing the way they did.
    pub to_rotation: Option<Rotation>,
    /// The exit is locked for an actor while these do not hold.
    pub if_: Vec<Cond>,
    pub locked_text: String,
    /// The flag that shows the exit, to an actor who carries it or to everyone once the world
    /// does. An exit without one is always shown.
    pub revealed_by_flag_id: Option<String>,
}
