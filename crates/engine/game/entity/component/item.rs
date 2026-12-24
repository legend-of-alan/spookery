//! Item counts, and the rule for shifting one, the same on every entity that holds items.

use crate::game::change::Change;
use crate::game::ecs;
use crate::game::entity::component::{self, Equipped};
use crate::game::pack_defs::entity;
use crate::Reason;
use spookery_protocol::ChangeValue;

/// An item: how many of it an entity holds.
pub struct Item;

impl ecs::Component for Item {
    type Value = u32;
    const ID: &'static str = "item";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor, entity::Kind::Place];
    component::store!(items: ecs::Map<entity::Id, Self>);
}

impl ecs::Mut<'_, Item> {
    /// Move the count of `entry_id` the entity holds as `shift_count` says. A count of 0 is no
    /// entry. An actor loses the gear they no longer hold from its slot.
    pub fn shift(&mut self, entry_id: &str, delta: i64, max: Option<i64>) -> Result<(), Reason> {
        self.check_write()?;
        let entry = (self.id.clone(), entry_id.to_string());
        let current = self.store().get(&entry).copied().unwrap_or(0);
        let next = shift_count(current, delta, max)?;
        let build_value = |count: u32| Some(ChangeValue::Number(count.into()));
        let change = Change::new(
            self.build_change_key(Some(entry_id)),
            build_value(current),
            build_value(next),
        );
        let (store, transaction) = self.store_mut();
        let next = (next > 0).then_some(next);
        store.set(transaction, entry, next, [change.into()]);
        let reader = self.writer.reader();
        if !reader.get::<Item>(self.id).contains(entry_id) {
            let slots = reader.get::<Equipped>(self.id);
            let slot_id = (slots.iter())
                .find(|(_, item_id)| *item_id == entry_id)
                .map(|(slot_id, _)| slot_id.to_string());
            if let Some(slot_id) = slot_id {
                (self.writer.get_mut::<Equipped>(self.id)).set(&slot_id, None)?;
            }
        }
        Ok(())
    }
}

/// `current` moved by `delta`. Removing from a count of 0 is `MISSING_ITEM`, and a shortfall from
/// a positive count is `OUT_OF_RANGE`. A positive `max` caps the result.
fn shift_count(current: u32, delta: i64, max: Option<i64>) -> Result<u32, Reason> {
    let current = i64::from(current);
    let mut next = current.checked_add(delta).ok_or(Reason::OutOfRange)?;
    if next < 0 {
        if current == 0 {
            return Err(Reason::MissingItem);
        }
        return Err(Reason::OutOfRange);
    }
    if delta > 0 {
        if let Some(cap) = max {
            if cap < 0 {
                return Err(Reason::OutOfRange);
            }
            next = next.min(cap);
        }
    }
    u32::try_from(next).map_err(|_| Reason::OutOfRange)
}
