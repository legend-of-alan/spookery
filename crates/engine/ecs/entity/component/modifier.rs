//! The stacks an actor holds of each modifier, and an actor's meter as it reads with them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ecs::change::{self, Change, ChangeValue};
use crate::ecs::component::meter::{self, Meter};
use crate::ecs::component::{Component, Mut, Ref};
use crate::ecs::entity;
use crate::ecs::{Reader, Writer};
use crate::pack_defs;
use crate::pack_defs::entity::ActorId;
use crate::Reason;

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

impl Component for Modifier {
    type Value = Modifier;
    const ID: &'static str = "modifier";
}

/// The modifier as a change value: its stacks, the tick it expires at and its longest ticks.
fn build_stacks_value(modifier: &Modifier) -> ChangeValue {
    let (stacks, until, max_ticks) = (&modifier.stacks, modifier.until, modifier.max_ticks);
    ChangeValue::Text(format!("{stacks:?} until {until} max_ticks {max_ticks}"))
}

/// Apply `add`, lasting `ticks`, at tick `now_ticks`. The ticks left plus `ticks` are the new
/// ticks left, capped at `max_ticks`, the longest `ticks` so far, this one included.
/// Below `max_stacks` it is one more stack. At the cap it replaces the first weakest
/// stack when its absolute value is larger. Stacks past a `max_stacks` the pack lowered
/// go first, weakest first.
pub(crate) fn stack(
    def: &pack_defs::modifier::Def,
    modifier: &mut Modifier,
    add: i64,
    ticks: u64,
    now_ticks: u64,
) {
    modifier.max_ticks = modifier.max_ticks.max(ticks);
    let left_ticks = modifier
        .until
        .saturating_sub(now_ticks)
        .saturating_add(ticks);
    modifier.until = now_ticks.saturating_add(left_ticks.min(modifier.max_ticks));
    while modifier.stacks.len() > def.max_stacks {
        if let Some(index) = find_weakest(&modifier.stacks) {
            modifier.stacks.remove(index);
        }
    }
    if modifier.stacks.len() < def.max_stacks {
        modifier.stacks.push(add);
        return;
    }
    let stronger = find_weakest(&modifier.stacks)
        .filter(|&index| add.unsigned_abs() > modifier.stacks[index].unsigned_abs());
    if let Some(index) = stronger {
        modifier.stacks[index] = add;
    }
}

/// The index of the first stack with the smallest absolute value, in one pass.
fn find_weakest(stacks: &[i64]) -> Option<usize> {
    stacks
        .iter()
        .enumerate()
        .min_by_key(|(_, stack)| stack.unsigned_abs())
        .map(|(index, _)| index)
}

/// Whether `modifier_defs` still define modifier `id` on the meter `modifier` was applied to.
pub(crate) fn is_defined(
    modifier_defs: &BTreeMap<String, pack_defs::modifier::Def>,
    id: &str,
    modifier: &Modifier,
) -> bool {
    modifier_defs
        .get(id)
        .is_some_and(|def| def.meter_id == modifier.meter_id)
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

impl Ref<'_, entity::Actors, Modifier> {
    /// What the actor's modifiers add to meter `meter_id`.
    pub fn sum(&self, meter_id: &str) -> Result<i64, Reason> {
        sum(self.iter().map(|(_, modifier)| modifier), meter_id)
    }
}

/// Meter `meter_id` on `actor_id` as rolls, costs, conditions and views read it: the stored meter
/// plus what the actor's modifiers add, inside the pack's bounds. `UNKNOWN_ID` when the meter is
/// not on the actor.
pub(crate) fn read_value(
    actors: Reader<'_, entity::Actors>,
    actor_id: &ActorId,
    meter_id: &str,
) -> Result<i64, Reason> {
    let modifiers = actors.get::<Modifier>(actor_id).sum(meter_id);
    read_pending_value(actors, actor_id, meter_id, modifiers)
}

/// The same with `modifiers` in place of what the actor's modifiers add, for a write that has not
/// landed: the same refusals as `read_value`, in the same order.
pub(in crate::ecs) fn read_pending_value(
    actors: Reader<'_, entity::Actors>,
    actor_id: &ActorId,
    meter_id: &str,
    modifiers: Result<i64, Reason>,
) -> Result<i64, Reason> {
    let def = actors
        .defs
        .get_meter_def(entity::IdRef::Actor(actor_id), meter_id);
    let meter = actors.get::<Meter>(actor_id).get_or_base(meter_id);
    let meter = meter.ok_or(Reason::UnknownId);
    meter::clamp_value(def.ok_or(Reason::UnknownId)?, &meter?, modifiers?)
}

impl Mut<'_, entity::Actors, Modifier> {
    /// Put `next` on as modifier `id`, `None` taking it off. The meter's key is counted when the
    /// stacks move, the meter must still read with `next` on, then the modifier's own key: the
    /// order the budget refuses in. When the stacks move it reports the meter's key with what the
    /// modifiers added before, and the change is read when the changes are taken. Taking one off
    /// checks no parent: the entry is its own evidence.
    pub fn set(&mut self, id: &str, next: Option<Modifier>) -> Result<(), Reason> {
        let (defs, actor_id) = (self.writer.defs, self.id);
        let actors = Reader::new(&*self.writer.components, defs);
        let modifier = actors.get::<Modifier>(actor_id).get(id);
        let meter_id = match (&next, modifier) {
            (Some(_), _) => defs
                .modifiers
                .get(id)
                .ok_or(Reason::UnknownId)?
                .meter_id
                .clone(),
            (None, Some(modifier)) => modifier.meter_id.clone(),
            (None, None) => return Ok(()),
        };
        if next.is_some() {
            self.check_exists()?;
        }
        let own = |modifier: Option<&Modifier>| modifier.map(build_stacks_value);
        let own = Change::new(
            self.build_change_key(Some(id)),
            own(modifier),
            own(next.as_ref()),
        );
        let stacks_move =
            modifier.map(|modifier| &modifier.stacks) != next.as_ref().map(|next| &next.stacks);
        let watched = change::Key::new(Meter::ID, entity::IdRef::Actor(actor_id), Some(&meter_id));
        if stacks_move {
            self.writer.transaction.count_key(&watched)?;
        }
        let others =
            (actors.get::<Modifier>(actor_id).iter()).filter(|(entry_id, _)| *entry_id != id);
        let with_next = sum(others.map(|(_, modifier)| modifier).chain(&next), &meter_id);
        if next.is_some() {
            read_pending_value(actors, actor_id, &meter_id, with_next)?;
        }
        let before = actors.get::<Modifier>(actor_id).sum(&meter_id);
        let watched = stacks_move.then_some(change::Report::Modifiers(watched, before));
        let reports = watched.into_iter().chain([own.into()]);
        let entry = (actor_id.clone(), id.to_string());
        let (modifiers, transaction) = self.store_mut();
        modifiers.set(transaction, entry, next, reports)
    }
}

impl Writer<'_, entity::Actors> {
    /// Take off every modifier whose tick has come by `world_time`, all its stacks at once.
    pub fn expire_modifiers(&mut self, world_time: u64) -> Result<(), Reason> {
        let actors = Reader::new(&*self.components, self.defs).query::<&Modifier>();
        let modifiers = actors.iter().flat_map(|entry| entry.iter_with_id());
        let due = modifiers.filter(|(_, _, modifier)| modifier.until <= world_time);
        let due: Vec<(ActorId, String)> =
            (due.map(|(actor_id, id, _)| (actor_id.clone(), id.to_string()))).collect();
        for (actor_id, id) in due {
            self.get_mut::<Modifier>(&actor_id).set(&id, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_fatigue(max_stacks: usize) -> pack_defs::modifier::Def {
        pack_defs::modifier::Def {
            meter_id: "vigor".to_string(),
            max_stacks,
            hidden: false,
        }
    }

    fn build_with_stacks(stacks: &[i64]) -> Modifier {
        Modifier {
            meter_id: "vigor".to_string(),
            until: 2,
            max_ticks: 10,
            stacks: stacks.to_vec(),
        }
    }

    #[test]
    fn a_lowered_cap_drops_the_weakest_extra_stacks_on_the_next_application() {
        let mut modifier = build_with_stacks(&[-1, -3, -2, -1]);
        stack(&build_fatigue(2), &mut modifier, -1, 10, 2);
        assert_eq!(modifier.stacks, vec![-3, -2]);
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
