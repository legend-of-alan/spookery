//! The entities of the save: their components, and how the save spells each entity's row.

pub mod component;
#[cfg(any(test, feature = "testing"))]
mod fixtures;
pub(in crate::game) mod rows;

pub(crate) use crate::pack_defs::entity::{Id, Kind};

use crate::ecs;
use crate::game::Save;

impl ecs::Reader<'_, Save> {
    /// Whether the save has the entity: an actor when it has a control type, and any other entity
    /// always, because only the pack knows which exist. Rules check those before they write.
    pub fn contains(self, id: &Id) -> bool {
        match id {
            Id::Actor(_) => self.get::<component::ControlType>(id).get().is_some(),
            _ => true,
        }
    }
}
