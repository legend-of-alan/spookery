//! Applying a modifier to an actor, and whether the pack still defines a modifier on an actor.

use std::collections::BTreeMap;

use crate::game::ecs;
use crate::game::entity::component::Modifier;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::PackDefs;
use crate::game::Save;
use crate::rules::meter;
use crate::Reason;

/// Apply one stack of modifier `modifier_id` to an actor that carries its meter, lasting `ticks`,
/// as `stack` says. An actor that does not carry the meter is refused before anything is counted.
/// Then the modifier's own key is counted, and the meter must still read with the stack on.
pub(crate) fn apply(
    defs: &PackDefs,
    world: &mut ecs::Writer<'_, Save>,
    actor_id: &ActorId,
    modifier_id: &str,
    add: i64,
    ticks: u64,
) -> Result<(), Reason> {
    let def = defs.modifiers.get(modifier_id).ok_or(Reason::UnknownId)?;
    let entity_id = entity::Id::Actor(actor_id.clone());
    meter::read_with_def(defs, world, &entity_id, &def.meter_id)?;
    let now_ticks = world.world_time;
    let previous = world
        .reader()
        .get::<Modifier>(&entity_id)
        .get(modifier_id)
        .cloned();
    let mut next = previous.unwrap_or_else(|| Modifier {
        meter_id: def.meter_id.clone(),
        until: now_ticks,
        max_ticks: 0,
        stacks: Vec::new(),
    });
    stack(def, &mut next, add, ticks, now_ticks);
    (world.get_mut::<Modifier>(&entity_id)).set(modifier_id, Some(next))?;
    meter::read_value(defs, world, &entity_id, &def.meter_id)?;
    Ok(())
}

/// Apply `add`, lasting `ticks`, at tick `now_ticks`. The ticks left plus `ticks` are the new
/// ticks left, capped at `max_ticks`, the longest `ticks` so far, this one included.
/// Below `max_stacks` it is one more stack. At the cap it replaces the first weakest
/// stack when its absolute value is larger. Stacks past a `max_stacks` the pack lowered
/// go first, weakest first.
fn stack(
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
    let replaced_index = find_weakest(&modifier.stacks)
        .filter(|&index| add.unsigned_abs() > modifier.stacks[index].unsigned_abs());
    if let Some(index) = replaced_index {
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

/// Whether `modifier_defs` still define modifier `modifier_id` on the meter `modifier` was applied
/// to.
pub(crate) fn is_defined(
    modifier_defs: &BTreeMap<String, pack_defs::modifier::Def>,
    modifier_id: &str,
    modifier: &Modifier,
) -> bool {
    modifier_defs
        .get(modifier_id)
        .is_some_and(|def| def.meter_id == modifier.meter_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lowered_cap_drops_the_weakest_extra_stacks_on_the_next_application() {
        let def = pack_defs::modifier::Def {
            meter_id: "vigor".to_string(),
            max_stacks: 2,
            hidden: false,
        };
        let mut modifier = Modifier {
            meter_id: "vigor".to_string(),
            until: 2,
            max_ticks: 10,
            stacks: vec![-1, -3, -2, -1],
        };
        stack(&def, &mut modifier, -1, 10, 2);
        assert_eq!(modifier.stacks, vec![-3, -2]);
    }
}
