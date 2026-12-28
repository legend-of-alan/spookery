//! The area each actor is in.

use std::collections::BTreeMap;

use crate::game::change;
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, AreaId};
use crate::Reason;

/// The area an actor is in. Every actor is in one.
pub struct Area;

impl ecs::Component for Area {
    type Value = AreaId;
    const ID: &'static str = "area";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(actor_areas: BTreeMap<entity::Id, AreaId>);
}

impl<'w> ecs::Ref<'w, '_, Area> {
    pub fn get(&self) -> Option<&'w AreaId> {
        self.store().get(self.id)
    }
}

impl ecs::Mut<'_, Area> {
    pub fn set(&mut self, area_id: AreaId) -> Result<(), Reason> {
        self.check_write()?;
        let before = self.store().get(self.id).cloned();
        let report = change::Report::Area(self.build_change_key(None), before);
        let (id, (store, transaction)) = (self.id.clone(), self.store_mut());
        store.set(transaction, id, Some(area_id), [report]);
        Ok(())
    }
}
