//! Flags: an id set on an entity, or not there.

use crate::game::change::Change;
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity;
use crate::Reason;
use spookery_protocol::ChangeValue;

/// A flag: set on an entity under its id, or not there.
pub struct Flag;

impl ecs::Component for Flag {
    type Value = ();
    const ID: &'static str = "flag";
    const KINDS: &'static [entity::Kind] = &[
        entity::Kind::Actor,
        entity::Kind::Place,
        entity::Kind::Path,
        entity::Kind::Story,
        entity::Kind::World,
    ];
    component::store!(flags: ecs::Map<entity::Id, Self>);
}

impl ecs::Mut<'_, Flag> {
    /// Set flag `entry_id`, or clear it.
    pub fn set(&mut self, entry_id: &str, on: bool) -> Result<(), Reason> {
        self.check_write()?;
        let (before, after) = (Some(ChangeValue::Bool(!on)), Some(ChangeValue::Bool(on)));
        let change = Change::new(self.build_change_key(Some(entry_id)), before, after);
        let entry = (self.id.clone(), entry_id.to_string());
        let (store, transaction) = self.store_mut();
        store.set(transaction, entry, on.then_some(()), [change.into()]);
        Ok(())
    }
}
