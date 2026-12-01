//! Flags: an id set on an entity, or not there.

use crate::ecs::component::{Component, Mut, Ref};
use crate::ecs::entity::in_collection;
use crate::ecs::{Reader, Save, Writer};
use crate::Reason;

/// A flag: set on an entity under its id, or not there.
pub struct Flag;

impl Component for Flag {
    type Value = ();
    const ID: &'static str = "flag";
}

impl Ref<'_, Save, Flag> {
    /// As on its collection.
    pub fn contains(&self, entry_id: &str) -> bool {
        let (save, defs) = (self.entities.components, self.entities.defs);
        in_collection!(self.id, [&save], |entities, id| {
            Reader::new(entities, defs)
                .get::<Flag>(id)
                .contains(entry_id)
        })
    }
}

impl Mut<'_, Save, Flag> {
    /// As on its collection.
    pub fn set(&mut self, entry_id: &str, on: bool) -> Result<(), Reason> {
        let (transaction, defs) = (&mut *self.writer.transaction, self.writer.defs);
        in_collection!(self.id, [&mut self.writer.components], |entities, id| {
            Writer::new(entities, transaction, defs)
                .get_mut::<Flag>(id)
                .set(entry_id, on)
        })
    }
}
