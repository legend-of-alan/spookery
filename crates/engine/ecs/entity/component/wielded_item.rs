//! The item each actor wields.

use crate::ecs::change::Change;
use crate::ecs::component::{build_text_value, Component, Item, Mut, Ref};
use crate::ecs::{entity, Reader};
use crate::Reason;

/// The item an actor wields, which they must hold.
pub struct WieldedItem;

impl Component for WieldedItem {
    type Value = String;
    const ID: &'static str = "wielded_item";
}

impl<'a> Ref<'a, entity::Actors, WieldedItem> {
    /// The item the actor wields.
    pub fn get(&self) -> Option<&'a str> {
        self.store().get(self.id).map(String::as_str)
    }
}

impl Mut<'_, entity::Actors, WieldedItem> {
    /// Wield `item_id`, which the actor must hold, or with `None` let go of what they wield.
    pub fn set(&mut self, item_id: Option<&str>) -> Result<(), Reason> {
        self.check_write()?;
        let key = self.build_change_key(None);
        let before = build_text_value(self.store().get(self.id));
        let reports = [Change::new(key, before, build_text_value(item_id)).into()];
        let items = Reader::new(&*self.writer.components).get::<Item>(self.id);
        if item_id.is_some_and(|item_id| !items.contains(item_id)) {
            return Err(Reason::MissingItem);
        }
        let (id, (wielded, transaction)) = (self.id.clone(), self.store_mut());
        wielded.set(transaction, id, item_id.map(String::from), reports)
    }
}
