//! End each timed action whose ticks have passed, a timed move's arrival among them, and run the
//! trigger pass after each.

use crate::game::ecs;
use crate::game::entity::component::{self, PendingAction};
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::Save;
use crate::intent::{Intent, Source, Target};
use crate::rules::gate;
use crate::Reason;

use crate::round;
use crate::round::stages::{start, triggers};

/// End every due action, earliest first. A travel whose actor is in another area by then is refused
/// `NOT_AT_EXIT`, since an exit id names an exit of one area only.
pub(crate) fn run(round: &mut round::Round<'_>, until_ticks: u64) -> Result<(), Reason> {
    let due_actions = take_due_actions(&mut round.world, until_ticks)?;
    for due_action in due_actions {
        let PendingAction {
            verb_id,
            source,
            target,
            area_id,
            rule_id,
        } = due_action.pending;
        let actor_id = &due_action.actor_id;
        let entity_id = entity::Id::Actor(actor_id.clone());
        if !(round.world.reader()).contains(&entity_id) {
            return Err(Reason::UnknownId);
        }
        let area = round.world.reader().get::<component::Area>(&entity_id);
        let notable_count_before = round.ledger.count_notable();
        let left_exits_area = matches!(target, Target::Exit(_)) && area.get() != Some(&area_id);
        let intent = Intent::end(round.world.round_index, actor_id, source, &verb_id, target);
        round.ledger.add_player_verb(&intent);
        if left_exits_area {
            start::refuse(
                round,
                &intent,
                gate::Refusal::new(&intent, Reason::NotAtExit),
            );
            continue;
        }
        let rule = round.defs.rules.get(&rule_id).ok_or(Reason::UnknownVerb)?;
        start::end(round, &intent, rule, due_action.until_ticks);
        triggers::run(round);
        if source == Source::Engine {
            round.habit_notable_count += round.ledger.count_notable() - notable_count_before;
        }
    }
    Ok(())
}

/// One action whose end tick has been reached. The actor is no longer busy.
struct DueAction {
    actor_id: ActorId,
    until_ticks: u64,
    pending: PendingAction,
}

/// Clear every action that ends at or before `until_ticks`, earliest first.
fn take_due_actions(
    world: &mut ecs::Writer<'_, Save>,
    until_ticks: u64,
) -> Result<Vec<DueAction>, Reason> {
    let mut due_keys: Vec<(u64, ActorId)> = Vec::new();
    for (entity_id, act) in world.reader().query::<&component::Act>().iter() {
        let act = act.get();
        if let (entity::Id::Actor(actor_id), Some(busy_until), Some(_)) =
            (entity_id, act.busy_until, &act.pending)
        {
            if busy_until <= until_ticks {
                due_keys.push((busy_until, actor_id.clone()));
            }
        }
    }
    due_keys.sort();
    let mut due_actions = Vec::new();
    for (busy_until, actor_id) in due_keys {
        let entity_id = entity::Id::Actor(actor_id.clone());
        let Some(pending) = world.get_mut::<component::Act>(&entity_id).take_pending()? else {
            continue;
        };
        due_actions.push(DueAction {
            actor_id,
            until_ticks: busy_until,
            pending,
        });
    }
    Ok(due_actions)
}
