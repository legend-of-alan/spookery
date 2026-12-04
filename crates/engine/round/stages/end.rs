//! End each timed action whose ticks have passed, a walk's arrival among them, and run the
//! trigger pass after each.

use crate::game::entity::component::PendingAction;
use crate::game::pack_defs::entity;
use crate::intent::Intent;
use crate::Reason;

use crate::round;
use crate::round::stages::{apply, triggers};

/// End every due action, earliest first.
pub(crate) fn run(round: &mut round::Round<'_>, until_ticks: u64) -> Result<(), Reason> {
    let due_actions = crate::rules::travel::take_due_actions(&mut round.world, until_ticks)?;
    for due_action in due_actions {
        let PendingAction {
            verb: verb_id,
            source,
            target,
            rule: rule_id,
        } = due_action.pending;
        let actor_id = &due_action.actor_id;
        if !(round.world.reader()).contains(&entity::Id::Actor(actor_id.clone())) {
            return Err(Reason::UnknownId);
        }
        let intent = Intent::end(round.world.round_index, actor_id, source, &verb_id, target);
        let rule = round.defs.rules.get(&rule_id).ok_or(Reason::UnknownVerb)?;
        apply::end(round, &intent, rule, due_action.until);
        triggers::run(round);
    }
    Ok(())
}
