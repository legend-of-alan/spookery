//! The gear each actor has equipped, one per slot.

use crate::game::change::Change;
use crate::game::ecs;
use crate::game::entity::component::{self, build_text_value, Item};
use crate::game::pack_defs::entity;
use crate::Reason;

/// The gear an actor has in a slot, by its item id, under the slot's id. The actor must hold it.
pub struct Equipped;

impl ecs::Component for Equipped {
    type Value = String;
    const ID: &'static str = "equipped";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(equipped: ecs::Map<entity::Id, Self>);
}

impl ecs::Mut<'_, Equipped> {
    /// Put `item_id`, which the actor must hold, in `slot_id`, or with `None` empty the slot.
    pub fn set(&mut self, slot_id: &str, item_id: Option<&str>) -> Result<(), Reason> {
        self.check_write()?;
        let reader = self.writer.reader();
        if item_id.is_some_and(|item_id| !reader.get::<Item>(self.id).contains(item_id)) {
            return Err(Reason::MissingItem);
        }
        let before = build_text_value(reader.get::<Equipped>(self.id).get(slot_id));
        let key = self.build_change_key(Some(slot_id));
        let change = Change::new(key, before, build_text_value(item_id));
        let entry = (self.id.clone(), slot_id.to_string());
        let (store, transaction) = self.store_mut();
        store.set(
            transaction,
            entry,
            item_id.map(String::from),
            [change.into()],
        );
        Ok(())
    }
}
