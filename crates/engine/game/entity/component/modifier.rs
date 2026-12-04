//! The stacks an actor holds of each modifier, and what they add to a meter.

use serde::{Deserialize, Serialize};

use crate::game::change::{self, Change};
use crate::game::ecs::{self, Component as _};
use crate::game::entity::component::{self, Meter};
use crate::game::pack_defs::entity;
use crate::game::Save;
use crate::Reason;
use spookery_protocol::ChangeValue;

/// One modifier on one actor: the meter it was applied to, the tick it expires at, the
/// longest `ticks` applied so far, and each application's magnitude. The meter is kept so migrate
/// can tell when the def now names another one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modifier {
    #[serde(rename = "meter")]
    pub meter_id: String,
    /// The tick it expires at.
    pub until: u64,
    /// The longest `ticks` applied so far, the most ticks a refresh leaves.
    pub max_ticks: u64,
    pub stacks: Vec<i64>,
}

impl ecs::Component for Modifier {
    type Value = Modifier;
    const ID: &'static str = "modifier";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(modifiers: ecs::Map<entity::Id, Self>);
}

/// The modifier as a change value: its stacks, the tick it expires at and its longest ticks.
fn build_stacks_value(modifier: &Modifier) -> ChangeValue {
    let (stacks, until, max_ticks) = (&modifier.stacks, modifier.until, modifier.max_ticks);
    ChangeValue::Text(format!("{stacks:?} until {until} max_ticks {max_ticks}"))
}

/// What the modifiers in `modifiers` add to meter `meter_id`: the sum of their stacks.
pub(crate) fn sum<'a>(
    modifiers: impl Iterator<Item = &'a Modifier>,
    meter_id: &str,
) -> Result<i64, Reason> {
    modifiers
        .filter(|modifier| modifier.meter_id == meter_id)
        .flat_map(|modifier| &modifier.stacks)
        .try_fold(0i64, |total, add| total.checked_add(*add))
        .ok_or(Reason::OutOfRange)
}

impl ecs::Ref<'_, '_, Modifier> {
    /// What the entity's modifiers add to meter `meter_id`.
    pub fn sum(&self, meter_id: &str) -> Result<i64, Reason> {
        sum(self.iter().map(|(_, modifier)| modifier), meter_id)
    }
}

impl ecs::Mut<'_, Modifier> {
    /// Put `next` on as modifier `entry_id`, `None` taking it off. When the stacks change it
    /// reports the meter's key with what the modifiers added before, and the change is read when
    /// the changes are taken. Taking one off checks no parent: the entry is its own evidence.
    pub fn set(&mut self, entry_id: &str, next: Option<Modifier>) -> Result<(), Reason> {
        let modifiers = self.writer.reader().get::<Modifier>(self.id);
        let previous = modifiers.get(entry_id);
        let Some(modifier) = next.as_ref().or(previous) else {
            return Ok(());
        };
        if next.is_some() {
            self.check_write()?;
        }
        let meter_id = &modifier.meter_id;
        let meter_key = change::Key::new(Meter::ID, self.id, Some(meter_id));
        let report = change::Report::Modifiers(meter_key, modifiers.sum(meter_id));
        let stacks_changed =
            previous.map(|modifier| &modifier.stacks) != next.as_ref().map(|next| &next.stacks);
        let build_value = |modifier: Option<&Modifier>| modifier.map(build_stacks_value);
        let own_key = self.build_change_key(Some(entry_id));
        let own_change = Change::new(own_key, build_value(previous), build_value(next.as_ref()));
        let reports = stacks_changed
            .then_some(report)
            .into_iter()
            .chain([own_change.into()]);
        let entry = (self.id.clone(), entry_id.to_string());
        let (store, transaction) = self.store_mut();
        Ok(store.set(transaction, entry, next, reports)?)
    }
}

impl ecs::Writer<'_, Save> {
    /// Take off every modifier whose tick has come by `world_time`, all its stacks at once.
    pub fn expire_modifiers(&mut self, world_time: u64) -> Result<(), Reason> {
        let modifiers = self.reader().query::<&Modifier>();
        let modifiers = (modifiers.iter()).flat_map(|(_, modifiers)| modifiers.iter_with_id());
        let due = modifiers.filter(|(_, _, modifier)| modifier.until <= world_time);
        let due: Vec<(entity::Id, String)> =
            (due.map(|(entity_id, id, _)| (entity_id.clone(), id.to_string()))).collect();
        for (entity_id, id) in due {
            self.get_mut::<Modifier>(&entity_id).set(&id, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn build_with_stacks(stacks: &[i64]) -> Modifier {
        Modifier {
            meter_id: "vigor".to_string(),
            until: 2,
            max_ticks: 10,
            stacks: stacks.to_vec(),
        }
    }

    #[test]
    fn sum_counts_only_the_named_meter_and_refuses_an_overflow() {
        let mut map = BTreeMap::from([("fatigue".to_string(), build_with_stacks(&[-1, -2]))]);
        map.insert(
            "calm".to_string(),
            Modifier {
                meter_id: "rest".to_string(),
                until: 2,
                max_ticks: 10,
                stacks: vec![5],
            },
        );
        assert_eq!(sum(map.values(), "vigor"), Ok(-3));
        assert_eq!(sum(map.values(), "nerve"), Ok(0));
        map.insert("vast".to_string(), build_with_stacks(&[i64::MIN]));
        assert_eq!(sum(map.values(), "vigor"), Err(Reason::OutOfRange));
    }
}
