//! End each timed action whose ticks have passed, a timed move's arrival among them, and run the
//! trigger pass after each.

use crate::game::ecs;
use crate::game::entity::component::{self, PendingAction};
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::Save;
use crate::intent::{Intent, Target};
use crate::rules::gate;
use crate::Reason;

use crate::round;
use crate::round::stages::{start, triggers};

/// End every due action, earliest first. A travel whose actor is in another area by then is refused
/// `NOT_AT_EXIT`, since an exit id names an exit of one area only.
pub(crate) fn run(round: &mut round::Round<'_>, until_ticks: u64) -> Result<(), Reason> {
    for (busy_until_ticks, actor_id) in list_due_actions(round.world.reader(), until_ticks) {
        let entity_id = entity::Id::Actor(actor_id.clone());
        if !(round.world.reader()).contains(&entity_id) {
            return Err(Reason::UnknownId);
        }
        let notable_entry_count_before = round.count_notable_entries();
        let mut act = round.world.get_mut::<component::Act>(&entity_id);
        let Some(pending) = act.take_pending()? else {
            continue;
        };
        let PendingAction {
            verb_id,
            source,
            target,
            area_id,
            rule_id,
        } = pending;
        let area = round.world.reader().get::<component::Area>(&entity_id);
        let left_exits_area = matches!(target, Target::Exit(_)) && area.get() != Some(&area_id);
        let intent = Intent::end(round.world.round_index, &actor_id, source, &verb_id, target);
        round.ledger.add_player_verb(&intent);
        if left_exits_area {
            start::refuse(
                round,
                &intent,
                gate::Refusal::new(&intent, Reason::NotAtExit),
            );
        } else {
            let rule = round.defs.rules.get(&rule_id).ok_or(Reason::UnknownVerb)?;
            start::end(round, &intent, rule, busy_until_ticks);
        }
        triggers::run_after_action(round, source, notable_entry_count_before);
    }
    Ok(())
}

/// When each action that ends at or before `until_ticks` ends, and whose it is, earliest first.
fn list_due_actions(reader: ecs::Reader<'_, Save>, until_ticks: u64) -> Vec<(u64, ActorId)> {
    let mut due_actions = Vec::new();
    for (entity_id, act) in reader.query::<&component::Act>().iter() {
        let act = act.get();
        if let (entity::Id::Actor(actor_id), Some(busy_until_ticks), Some(_)) =
            (entity_id, act.busy_until_ticks, &act.pending)
        {
            if busy_until_ticks <= until_ticks {
                due_actions.push((busy_until_ticks, actor_id.clone()));
            }
        }
    }
    due_actions.sort();
    due_actions
}
