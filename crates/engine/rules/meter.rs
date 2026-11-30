//! An entity's meters, read and shifted against the pack's defs.

use crate::ecs;
use crate::entity;
use crate::game::component::Meter;
use crate::game::entity::globals;
use crate::game::Save;
use crate::pack_defs;
use crate::pack_defs::PackDefs;
use crate::rules::modifier;
use crate::Reason;

/// Meter `meter_id` on `entity_id` as rolls, costs, conditions and views read it: the meter as
/// the entity holds it, plus what its modifiers add, inside the pack's bounds. `UNKNOWN_ID` when
/// the entity does not carry the meter.
pub(crate) fn read_value(
    defs: &PackDefs,
    world: &ecs::World<Save>,
    entity_id: &entity::Id,
    meter_id: &str,
) -> Result<i64, Reason> {
    let (def, current) = read_with_def(defs, world, entity_id, meter_id)?;
    clamp_value(def, &current, modifier::sum(world, entity_id, meter_id)?)
}

/// Shift meter `meter_id` on `entity_id` by `delta` inside its bounds. A meter back at the pack's
/// base leaves the save. `UNKNOWN_ID` when the entity does not carry the meter.
pub(crate) fn shift(
    defs: &PackDefs,
    world: &mut ecs::World<Save>,
    entity_id: &entity::Id,
    meter_id: &str,
    delta: i64,
) -> Result<(), Reason> {
    let (def, current) = read_with_def(defs, world, entity_id, meter_id)?;
    let offset = current
        .offset
        .checked_add(delta)
        .ok_or(Reason::OutOfRange)?;
    if !is_storable(def, current.base, offset) {
        return Err(Reason::OutOfRange);
    }
    let next = Meter { offset, ..current };
    let next = (next != Meter::from_def(def)).then_some(next);
    match entity_id {
        entity::Id::Actor(id) => (world.actors_mut().get_mut::<Meter>(id)).set(meter_id, next),
        entity::Id::Place(id) => (world.places_mut().get_mut::<Meter>(id)).set(meter_id, next),
        entity::Id::Path(id) => (world.paths_mut().get_mut::<Meter>(id)).set(meter_id, next),
        entity::Id::Story(id) => (world.stories_mut().get_mut::<Meter>(id)).set(meter_id, next),
        entity::Id::Global => {
            (world.globals_mut().get_mut::<Meter>(&globals::Id)).set(meter_id, next)
        }
    }
}

/// Meter `meter_id`'s def, and the meter as `entity_id` holds it: its save row, or
/// `Meter::from_def` when it has none. `UNKNOWN_ID` when the entity does not carry the meter.
pub(crate) fn read_with_def<'d>(
    defs: &'d PackDefs,
    world: &ecs::World<Save>,
    entity_id: &entity::Id,
    meter_id: &str,
) -> Result<(&'d pack_defs::meter::Def, Meter), Reason> {
    let def = defs.get_meter_def(entity_id.as_ref(), meter_id);
    let def = def.ok_or(Reason::UnknownId)?;
    if matches!(entity_id, entity::Id::Actor(id) if !world.actors().contains(id)) {
        return Err(Reason::UnknownId);
    }
    let row = match entity_id {
        entity::Id::Actor(id) => world.actors().get::<Meter>(id).get(meter_id),
        entity::Id::Place(id) => world.places().get::<Meter>(id).get(meter_id),
        entity::Id::Path(id) => world.paths().get::<Meter>(id).get(meter_id),
        entity::Id::Story(id) => world.stories().get::<Meter>(id).get(meter_id),
        entity::Id::Global => (world.globals().get::<Meter>(&globals::Id)).get(meter_id),
    };
    Ok((def, row.copied().unwrap_or(Meter::from_def(def))))
}

/// `base + offset`, plus what the entity's modifiers add to this meter, clamped to the bounds.
pub(crate) fn clamp_value(
    def: &pack_defs::meter::Def,
    meter: &Meter,
    modifier_sum: i64,
) -> Result<i64, Reason> {
    let sum = meter
        .base
        .checked_add(meter.offset)
        .and_then(|sum| sum.checked_add(modifier_sum))
        .ok_or(Reason::OutOfRange)?;
    Ok(sum.clamp(def.min, def.max))
}

/// `base` is inside `[min, base_cap]`, and `base + offset` fits in `i64`.
/// A sum outside `[min, max]` still returns true. `clamp_value` clamps that.
pub(crate) fn is_storable(def: &pack_defs::meter::Def, base: i64, offset: i64) -> bool {
    (def.min..=def.base_cap).contains(&base) && base.checked_add(offset).is_some()
}

impl Meter {
    /// The meter an entity with no save row reads: `def`'s base, with no offset.
    pub(crate) fn from_def(def: &pack_defs::meter::Def) -> Meter {
        Meter {
            base: def.base,
            offset: 0,
        }
    }
}

impl pack_defs::meter::Def {
    /// Whether this meter is on `entity_id`.
    pub(crate) fn is_on(&self, entity_id: entity::IdRef<'_>) -> bool {
        match &self.entity_id {
            None => matches!(entity_id, entity::IdRef::Actor(_)),
            Some(id) => id.as_ref() == entity_id,
        }
    }

    /// Whether this meter is on every actor, or on one actor.
    pub(crate) fn is_on_actor(&self) -> bool {
        matches!(self.entity_id, None | Some(entity::Id::Actor(_)))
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
    fn is_storable_accepts_a_sum_past_max_and_clamp_value_clamps_it() {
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
    fn is_storable_refuses_a_sum_that_does_not_fit() {
        assert!(!is_storable(&build_vigor(), 3, i64::MAX));
    }
}
