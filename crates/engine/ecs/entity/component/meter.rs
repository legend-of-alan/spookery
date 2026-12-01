//! Lookups in the pack's meters, and a meter's live value on its entity.

use serde::{Deserialize, Serialize};

use crate::ecs::change;
use crate::ecs::component::{modifier, Component, Mut, Ref};
use crate::ecs::entity::{self, in_collection};
use crate::ecs::prelude::*;
use crate::ecs::{Reader, Save, Writer};
use crate::pack_defs;
use crate::pack_defs::PackDefs;
use crate::Reason;

impl pack_defs::meter::Def {
    /// Whether this meter is on `id`.
    pub fn is_on(&self, id: entity::IdRef<'_>) -> bool {
        match &self.entity_id {
            None => matches!(id, entity::IdRef::Actor(_)),
            Some(entity_id) => entity_id.as_ref() == id,
        }
    }

    /// Whether this meter is on every actor, or on one actor.
    pub fn is_actor_meter(&self) -> bool {
        matches!(self.entity_id, None | Some(pack_defs::entity::Id::Actor(_)))
    }
}

impl PackDefs {
    /// The def of meter `meter_id` on `entity_id`, when that meter is on that entity.
    pub(crate) fn get_meter_def(
        &self,
        entity_id: entity::IdRef<'_>,
        meter_id: &str,
    ) -> Option<&pack_defs::meter::Def> {
        match entity_id {
            entity::IdRef::Global => self.world_meters.get(meter_id),
            _ => self.meters.get(meter_id).filter(|def| def.is_on(entity_id)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meter {
    pub base: i64,
    pub offset: i64,
}

impl Meter {
    /// The meter an entity with no save row reads: `def`'s base, with no offset.
    pub fn at_base(def: &pack_defs::meter::Def) -> Meter {
        Meter {
            base: def.base,
            offset: 0,
        }
    }
}

/// A change to a meter's offset. A journal line writes it as `"write":"offset","delta":<n>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "write", content = "delta", rename_all = "snake_case")]
pub enum Write {
    Offset(i64),
}

/// `base` is inside `[min, base_cap]`, and `base + offset` fits in `i64`.
/// A sum outside `[min, max]` still returns true. `clamp_value` clamps that.
pub(crate) fn is_storable(def: &pack_defs::meter::Def, base: i64, offset: i64) -> bool {
    (def.min..=def.base_cap).contains(&base) && base.checked_add(offset).is_some()
}

/// `base + offset`, plus what the entity's modifiers add to this meter, clamped to the bounds.
pub(crate) fn clamp_value(
    def: &pack_defs::meter::Def,
    meter: &Meter,
    modifiers: i64,
) -> Result<i64, Reason> {
    let sum = meter
        .base
        .checked_add(meter.offset)
        .and_then(|sum| sum.checked_add(modifiers))
        .ok_or(Reason::OutOfRange)?;
    Ok(sum.clamp(def.min, def.max))
}

/// `meter` with its offset moved by `delta` inside `def`'s bounds.
fn shift(meter: Meter, def: &pack_defs::meter::Def, delta: i64) -> Result<Meter, Reason> {
    let offset = meter.offset.checked_add(delta).ok_or(Reason::OutOfRange)?;
    if !is_storable(def, meter.base, offset) {
        return Err(Reason::OutOfRange);
    }
    Ok(Meter { offset, ..meter })
}

impl Component for Meter {
    type Value = Meter;
    const ID: &'static str = "meter";
}

impl<E: entity::Has<Meter, Store = entity::MapStore<E, Meter>>> Ref<'_, E, Meter> {
    /// Meter `entry_id` as the entity holds it: its save row, or `Meter::at_base` when it has
    /// none. `None` when the entity does not carry the meter.
    pub fn get_or_base(&self, entry_id: &str) -> Option<Meter> {
        let def = (self.entities.defs).get_meter_def(self.id.as_id_ref(), entry_id)?;
        let meter = self.get(entry_id).copied();
        (self.entities.contains(self.id)).then(|| meter.unwrap_or(Meter::at_base(def)))
    }
}

impl<E: entity::Has<Meter, Store = entity::MapStore<E, Meter>>> Mut<'_, E, Meter> {
    /// Move meter `entry_id` by `delta` inside its bounds. A meter back at the pack's base leaves the
    /// save. It reports the meter's key with the meter it replaced; the change is read, as rules
    /// read the meter, when the changes are taken.
    pub fn shift(&mut self, entry_id: &str, delta: i64) -> Result<(), Reason> {
        self.check_exists()?;
        let id = self.id.as_id_ref();
        let def = (self.writer.defs.get_meter_def(id, entry_id)).ok_or(Reason::UnknownId)?;
        let pack_base = Meter::at_base(def);
        let entry = (self.id.clone(), entry_id.to_string());
        let meter = self.store().get(&entry).copied().unwrap_or(pack_base);
        let next = shift(meter, def, delta)?;
        let report = change::Report::Meter(self.build_change_key(Some(entry_id)), Some(meter));
        let next = (next != pack_base).then_some(next);
        let (store, transaction) = self.store_mut();
        store.set(transaction, entry, next, [report])
    }

    /// Give the entity meter `entry_id` as `meter` says, `None` taking it off, outside a round's
    /// rules: migrate and fixtures. It reports as `shift` does. Taking a meter off checks no
    /// parent: the entry is its own evidence.
    pub fn set(&mut self, entry_id: &str, meter: Option<Meter>) -> Result<(), Reason> {
        if meter.is_some() {
            self.check_exists()?;
        }
        let entry = (self.id.clone(), entry_id.to_string());
        let previous = self.store().get(&entry).copied();
        let report = change::Report::Meter(self.build_change_key(Some(entry_id)), previous);
        let (store, transaction) = self.store_mut();
        store.set(transaction, entry, meter, [report])
    }
}

impl Ref<'_, Save, Meter> {
    /// Meter `entry_id` as rolls, conditions and views read it: the stored meter inside the pack's
    /// bounds, plus an actor's modifiers (`modifier::read_value`). `UNKNOWN_ID` when the entity
    /// does not carry the meter.
    pub fn read_value(&self, entry_id: &str) -> Result<i64, Reason> {
        let (save, defs) = (self.entities.components, self.entities.defs);
        match self.id {
            pack_defs::entity::Id::Actor(actor_id) => {
                modifier::read_value(Reader::new(&save.actors, defs), actor_id, entry_id)
            }
            id => {
                let def = defs
                    .get_meter_def(id.as_ref(), entry_id)
                    .ok_or(Reason::UnknownId);
                let meter = in_collection!(id, [&save], |entities, id| {
                    Reader::new(entities, defs)
                        .get::<Meter>(id)
                        .get_or_base(entry_id)
                });
                clamp_value(def?, &meter.ok_or(Reason::UnknownId)?, 0)
            }
        }
    }
}

impl Mut<'_, Save, Meter> {
    /// As on its collection.
    pub fn shift(&mut self, entry_id: &str, delta: i64) -> Result<(), Reason> {
        let (transaction, defs) = (&mut *self.writer.transaction, self.writer.defs);
        in_collection!(self.id, [&mut self.writer.components], |entities, id| {
            Writer::new(entities, transaction, defs)
                .get_mut::<Meter>(id)
                .shift(entry_id, delta)
        })
    }

    /// As on its collection: migrate and fixtures.
    pub fn set(&mut self, entry_id: &str, meter: Option<Meter>) -> Result<(), Reason> {
        let (transaction, defs) = (&mut *self.writer.transaction, self.writer.defs);
        in_collection!(self.id, [&mut self.writer.components], |entities, id| {
            Writer::new(entities, transaction, defs)
                .get_mut::<Meter>(id)
                .set(entry_id, meter)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_vigor() -> pack_defs::meter::Def {
        pack_defs::meter::Def {
            name: String::new(),
            min: 0,
            base_cap: 100,
            max: 110,
            base: 1,
            hidden: false,
            entity_id: None,
        }
    }

    #[test]
    fn stored_accepts_a_sum_past_max_and_current_clamps() {
        let def = build_vigor();
        assert!(is_storable(&def, 100, 20));
        let meter = Meter {
            base: 100,
            offset: 20,
        };
        assert_eq!(clamp_value(&def, &meter, 0).unwrap(), 110);
        assert_eq!(clamp_value(&def, &meter, -15).unwrap(), 105);
    }

    #[test]
    fn stored_rejects_a_sum_that_does_not_fit() {
        assert!(!is_storable(&build_vigor(), 3, i64::MAX));
    }
}
