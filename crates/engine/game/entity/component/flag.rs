//! Flags: an id set on an entity, or not there.

use crate::ecs;

/// A flag: set on an entity under its id, or not there.
pub struct Flag;

impl ecs::Component for Flag {
    type Value = ();
    const ID: &'static str = "flag";
}
