//! The meters an entity holds, as the save keeps them.

use serde::{Deserialize, Serialize};

use crate::ecs::change;
use crate::ecs::component::{Component, Mut, Ref};
use crate::ecs::entity::{self, in_collection};
use crate::ecs::{Reader, Save, Writer};
use crate::Reason;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meter {
    pub base: i64,
    pub offset: i64,
}

/// A change to a meter's offset. A journal line writes it as `"write":"offset","delta":<n>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "write", content = "delta", rename_all = "snake_case")]
pub enum Write {
    Offset(i64),
}

impl Component for Meter {
    type Value = Meter;
    const ID: &'static str = "meter";
}

impl<E: entity::Has<Meter, Store = entity::MapStore<E, Meter>>> Mut<'_, E, Meter> {
    /// Give the entity meter `entry_id` as `meter` says, `None` taking its row off. It reports the
    /// meter's key with the row it replaced; the change is read, as rules read the meter, when
    /// the changes are taken. Taking a row off checks no parent: the entry is its own evidence.
    pub fn set(&mut self, entry_id: &str, meter: Option<Meter>) -> Result<(), Reason> {
        if meter.is_some() {
            self.check_write()?;
        }
        let entry = (self.id.clone(), entry_id.to_string());
        let previous = self.store().get(&entry).copied();
        let report = change::Report::Meter(self.build_change_key(Some(entry_id)), previous);
        let (store, transaction) = self.store_mut();
        store.set(transaction, entry, meter, [report])
    }
}

impl<'a> Ref<'a, Save, Meter> {
    /// As on its collection.
    pub fn get(&self, entry_id: &str) -> Option<&'a Meter> {
        let save = self.entities.components;
        in_collection!(self.id, [&save], |entities, id| {
            Reader::new(entities).get::<Meter>(id).get(entry_id)
        })
    }
}

impl Mut<'_, Save, Meter> {
    /// As on its collection.
    pub fn set(&mut self, entry_id: &str, meter: Option<Meter>) -> Result<(), Reason> {
        let transaction = &mut *self.writer.transaction;
        in_collection!(self.id, [&mut self.writer.components], |entities, id| {
            Writer::new(entities, transaction)
                .get_mut::<Meter>(id)
                .set(entry_id, meter)
        })
    }
}
