//! The meters an entity holds, as the save keeps them.

use serde::{Deserialize, Serialize};

use crate::game::change;
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity;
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

impl ecs::Component for Meter {
    type Value = Meter;
    const ID: &'static str = "meter";
    const KINDS: &'static [entity::Kind] = &[
        entity::Kind::Actor,
        entity::Kind::Place,
        entity::Kind::Path,
        entity::Kind::Story,
        entity::Kind::World,
    ];
    component::store!(meters: ecs::Map<entity::Id, Self>);
}

impl ecs::Mut<'_, Meter> {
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
        store.set(transaction, entry, meter, [report]);
        Ok(())
    }
}
