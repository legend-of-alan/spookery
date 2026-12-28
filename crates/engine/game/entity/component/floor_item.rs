//! The items lying on an area's floor, counted by tile.

use std::collections::BTreeMap;

use crate::game::change::Change;
use crate::game::ecs;
use crate::game::entity::component::{self, item::shift_count};
use crate::game::pack_defs::entity;
use crate::game::pack_defs::grid::{FloorItemCounts, Position};
use crate::Reason;
use spookery_protocol::ChangeValue;

/// An area's floor items: how many of each lie on each tile.
pub struct FloorItem;

impl ecs::Component for FloorItem {
    type Value = FloorItemCounts;
    const ID: &'static str = "floor_item";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Area];
    component::store!(floor_items: BTreeMap<entity::Id, FloorItemCounts>);
}

impl<'w> ecs::Ref<'w, '_, FloorItem> {
    /// Each item on the area's floor: its tile, its id and its count, by tile and then id.
    pub fn iter(&self) -> impl Iterator<Item = (Position, &'w str, u32)> + use<'w> {
        let counts = self.store().get(self.id).into_iter().flatten();
        counts.map(|((position, item_id), count)| (*position, item_id.as_str(), *count))
    }
}

impl ecs::Mut<'_, FloorItem> {
    /// Move the count of `item_id` on the tile at `position` as `shift_count` says. A count of 0
    /// leaves none there.
    pub fn shift(
        &mut self,
        position: Position,
        item_id: &str,
        delta: i64,
        max: Option<i64>,
    ) -> Result<(), Reason> {
        self.check_write()?;
        let mut counts = self.store().get(self.id).cloned().unwrap_or_default();
        let count_key = (position, item_id.to_string());
        let current = counts.remove(&count_key).unwrap_or(0);
        let next = shift_count(current, delta, max)?;
        if next > 0 {
            counts.insert(count_key, next);
        }
        let entry_id = format!("{item_id} {},{}", position[0], position[1]);
        let build_value = |count: u32| Some(ChangeValue::Number(count.into()));
        let change = Change::new(
            self.build_change_key(Some(&entry_id)),
            build_value(current),
            build_value(next),
        );
        let (id, (store, transaction)) = (self.id.clone(), self.store_mut());
        let counts = (!counts.is_empty()).then_some(counts);
        store.set(transaction, id, counts, [change.into()]);
        Ok(())
    }
}
