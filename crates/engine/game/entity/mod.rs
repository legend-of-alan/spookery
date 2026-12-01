//! The entities of the save: their components, and how the save spells each entity's row.

pub mod component;
pub(in crate::game) mod rows;

pub(crate) use crate::pack_defs::entity::{Id, Kind};

use std::collections::BTreeSet;

use crate::ecs;
use crate::game::{Save, WORLD_ACCESS};

impl<'w> ecs::Reader<'w, Save> {
    /// The ids of the entities that exist.
    pub fn entity_ids(self) -> &'w BTreeSet<Id> {
        &self.state(WORLD_ACCESS).entity_ids
    }

    /// Whether the entity exists: it was spawned, and not despawned since.
    pub fn contains(self, id: &Id) -> bool {
        self.entity_ids().contains(id)
    }
}
