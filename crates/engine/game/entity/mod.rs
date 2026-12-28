//! The entities of the save: their components, and how the save spells each entity's row.

pub mod component;
pub(in crate::game) mod save_serde;

use std::collections::BTreeSet;

use super::pack_defs;
use super::{ecs, Save, WORLD_ACCESS};

impl<'w> ecs::Reader<'w, Save> {
    /// The ids of the entities that exist.
    pub fn entity_ids(self) -> &'w BTreeSet<pack_defs::entity::Id> {
        &self.state(WORLD_ACCESS).entity_ids
    }

    /// Whether the entity exists: it was spawned, and not despawned since.
    pub fn contains(self, id: &pack_defs::entity::Id) -> bool {
        self.entity_ids().contains(id)
    }
}
