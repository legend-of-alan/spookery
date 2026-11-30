//! An open pack's ECS world and the defs it is read against.

use std::sync::Arc;

use crate::ecs::{self, Save};
use crate::pack_defs::PackDefs;

/// The ECS world of a pack in play, which holds its save, and the pack's defs the world is read
/// against. The session owns it, and lends its defs and its world to the round.
pub(crate) struct Instance {
    world: ecs::World,
    defs: Arc<PackDefs>,
}

impl Instance {
    /// The instance of `save`, read against `defs`.
    pub(crate) fn new(save: Save, defs: Arc<PackDefs>) -> Self {
        let world = ecs::World::new(save);
        Self { world, defs }
    }

    pub(crate) fn world(&self) -> &ecs::World {
        &self.world
    }

    pub(crate) fn defs(&self) -> &Arc<PackDefs> {
        &self.defs
    }

    /// The defs, and the world to write against them.
    pub(crate) fn split_mut(&mut self) -> (&PackDefs, &mut ecs::World) {
        (&self.defs, &mut self.world)
    }
}
