//! The item each actor wields.

use std::collections::BTreeMap;

use crate::game::change::Change;
use crate::game::ecs;
use crate::game::entity::component::{self, build_text_value, Item};
use crate::game::pack_defs::entity;
use crate::Reason;

/// The item an actor wields, which they must hold.
pub struct WieldedItemId;

impl ecs::Component for WieldedItemId {
    type Value = String;
    const ID: &'static str = "wielded_item";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(wielded_item_ids: BTreeMap<entity::Id, String>);
}

impl<'w> ecs::Ref<'w, '_, WieldedItemId> {
    /// The item the actor wields.
    pub fn get(&self) -> Option<&'w str> {
        self.store().get(self.id).map(String::as_str)
    }
}

impl ecs::Mut<'_, WieldedItemId> {
    /// Wield `item_id`, which the actor must hold, or with `None` let go of what they wield.
    pub fn set(&mut self, item_id: Option<&str>) -> Result<(), Reason> {
        self.check_write()?;
        let key = self.build_change_key(None);
        let before = build_text_value(self.store().get(self.id));
        let reports = [Change::new(key, before, build_text_value(item_id)).into()];
        let items = self.writer.reader().get::<Item>(self.id);
        if item_id.is_some_and(|item_id| !items.contains(item_id)) {
            return Err(Reason::MissingItem);
        }
        let (id, (store, transaction)) = (self.id.clone(), self.store_mut());
        store.set(transaction, id, item_id.map(String::from), reports);
        Ok(())
    }
}
