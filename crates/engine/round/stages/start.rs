//! Start each action: gate it again, pay for it, and end it now or leave it pending.

use crate::game::entity::component::{self, PendingAction};
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::rule::Rule;
use crate::intent::Intent;
use crate::rules::context::Context;
use crate::rules::cost;
use crate::rules::effect::{self, Effect};
use crate::rules::expansion::{self, Cause, Expansion};
use crate::rules::gate;
use crate::rules::roll;
use crate::rules::travel;
use crate::rules::travel::exit::Exit;
use crate::store::journal::line::Step;
use crate::Reason;

use crate::round;
use crate::round::stages::advance;
use crate::round::stages::pick::{Candidate, Resolution};
use crate::round::stages::triggers;

/// What became of one rule's effects in `land`.
pub(crate) enum Landing {
    Landed,
    Refused,
    /// Refused `BUDGET`: the round's state keys are spent.
    OverBudget,
}

pub(crate) fn run(
    round: &mut round::Round<'_>,
    candidates: Vec<Candidate<'_>>,
    time: &advance::Time,
) {
    let max_npcs = round.defs.budget.max_npcs_acting;
    let mut slots = 0u64;
    let mut keys_spent = false;
    for Candidate { intent, resolution } in candidates {
        let intent = &intent;
        let entity_id = intent.actor_id.clone().map(entity::Id::Actor);
        let reader = round.world.reader();
        let is_pc = |id| reader.get::<component::ControlType>(id).is_pc();
        let spends_slot = entity_id.as_ref().is_some_and(|id| !is_pc(id));
        if keys_spent || (spends_slot && slots >= max_npcs) {
            let refusal = gate::Refusal::new(intent, Reason::Budget);
            refuse(round, intent, refusal);
            continue;
        }
        let savepoint = round.world.build_savepoint();
        let landing = match resolution {
            Resolution::Ready { rule } => {
                let context = Context::new(round.defs, &round.world, round.presence, intent);
                if let Err(refusal) = gate::admit(&context, rule, None) {
                    refuse(round, intent, refusal);
                    continue;
                }
                let at_ticks = time.world_time_before;
                start(round, intent, rule, at_ticks)
            }
            Resolution::Cancel => cancel(round, intent),
            Resolution::Refused(refusal) => {
                refuse(round, intent, refusal);
                continue;
            }
        };
        match landing {
            Landing::Landed if spends_slot => slots += 1,
            Landing::Landed => {}
            Landing::Refused => round.world.rollback(savepoint),
            Landing::OverBudget => {
                round.world.rollback(savepoint);
                keys_spent = true;
            }
        }
        triggers::run(round);
    }
}

/// Start an action at `at_ticks`: pay the start cost and the exit's, and count the act when the
/// rule asks. An action that takes no time ends now. One that takes time is left pending
/// until its ticks pass, and a walk puts the actor on the exit, in neither place.
fn start(round: &mut round::Round<'_>, intent: &Intent, rule: &Rule, at_ticks: u64) -> Landing {
    let context = Context::new(round.defs, &round.world, round.presence, intent);
    let exit = travel::find_exit(&context, rule).ok().flatten();
    let ticks = match travel::read_span_ticks(&context, rule) {
        Ok(ticks) => ticks,
        Err(reason) => {
            refuse(round, intent, gate::Refusal::new(intent, reason));
            return classify_landing(reason);
        }
    };
    let mut costs = rule
        .start_cost
        .iter()
        .chain(exit.map(|exit| &exit.path_def.cost));
    let mut started = costs
        .try_for_each(|cost| cost::pay(round.defs, &mut round.world, round.presence, intent, cost));
    if rule.start_counts_as_act {
        started = started.and_then(|()| count_act(round, intent));
    }
    if ticks > 0 {
        let until_ticks = at_ticks + ticks;
        started = started.and_then(|()| pend(round, intent, rule, exit, until_ticks));
    }
    if let Err(reason) = started {
        refuse(round, intent, gate::Refusal::new(intent, reason));
        return classify_landing(reason);
    }
    if ticks > 0 {
        round.ledger.extra_steps.push(Step::Rule(rule.id.clone()));
        return Landing::Landed;
    }
    end(round, intent, rule, at_ticks)
}

/// Drop the actor's action under way, with no refund, if the gate still allows it now. Its
/// end never runs.
fn cancel(round: &mut round::Round<'_>, intent: &Intent) -> Landing {
    let context = Context::new(round.defs, &round.world, round.presence, intent);
    if let Err(refusal) = gate::admit_cancel(&context) {
        refuse(round, intent, refusal);
        return Landing::Refused;
    }
    let entity_id = (intent.actor_id.clone().map(entity::Id::Actor)).ok_or(Reason::UnknownId);
    match entity_id.and_then(|id| (round.world.get_mut::<component::Act>(&id)).take_pending()) {
        Ok(_) => Landing::Landed,
        Err(reason) => {
            refuse(round, intent, gate::Refusal::new(intent, reason));
            classify_landing(reason)
        }
    }
}

/// Leave `rule` pending until `until_ticks`. A walk first puts the actor on its path.
fn pend(
    round: &mut round::Round<'_>,
    intent: &Intent,
    rule: &Rule,
    exit: Option<Exit<'_>>,
    until_ticks: u64,
) -> Result<(), Reason> {
    let actor_id = intent.actor_id.as_ref().ok_or(Reason::UnknownId)?;
    let entity_id = entity::Id::Actor(actor_id.clone());
    if let Some(exit) = exit {
        let from = (round.world.reader().get::<component::Position>(&entity_id)).get();
        let kind = effect::Kind::Move {
            actor_id: actor_id.clone(),
            from: from.ok_or(Reason::UnknownId)?.clone(),
            to: exit.build_walker_position(),
            arrived_at: None,
        };
        let effect = Effect::new(intent.actor_id.as_ref(), &intent.id, kind);
        effect
            .clone()
            .apply(round.defs, &mut round.world, round.presence, intent)?;
        round.ledger.effects.push(effect);
    }
    let pending_action = PendingAction {
        verb_id: intent.verb_id.clone(),
        source: intent.source,
        target: intent.target.clone(),
        rule_id: rule.id.clone(),
    };
    (round.world.get_mut::<component::Act>(&entity_id)).set_busy(until_ticks, Some(pending_action))
}

/// End an action at `at_ticks`: pay the end cost, count the act when the rule asks, keep
/// the actor busy through the rule's cooldown, then land every effect the rule expands to, a
/// walk's arrival stamped `at_ticks`. A refusal is journaled and the round goes on.
pub(crate) fn end(
    round: &mut round::Round<'_>,
    intent: &Intent,
    rule: &Rule,
    at_ticks: u64,
) -> Landing {
    let context = Context::new(round.defs, &round.world, round.presence, intent);
    let (ledger, actor_id) = (&mut round.ledger, intent.actor_id.as_ref());
    let mut roller = round.dice.build_roller(ledger, &rule.id, actor_id);
    let mut expansion = match expansion::expand(&context, rule, Cause::End, &mut roller) {
        Ok(expansion) => expansion,
        Err(reason) => {
            refuse(round, intent, gate::Refusal::new(intent, reason));
            return classify_landing(reason);
        }
    };
    for effect in &mut expansion.effects {
        if let effect::Kind::Move { arrived_at, .. } = &mut effect.kind {
            *arrived_at = Some(at_ticks);
        }
    }
    let savepoint = round.world.build_savepoint();
    let mut ended = match &rule.end_cost {
        Some(cost) => cost::pay(round.defs, &mut round.world, round.presence, intent, cost),
        None => Ok(()),
    };
    if rule.end_counts_as_act {
        ended = ended.and_then(|()| count_act(round, intent));
    }
    if rule.cooldown_ticks > 0 {
        ended = ended.and_then(|()| {
            let actor_id = intent.actor_id.as_ref().ok_or(Reason::UnknownId)?;
            let entity_id = entity::Id::Actor(actor_id.clone());
            (round.world.get_mut::<component::Act>(&entity_id))
                .set_busy(at_ticks + rule.cooldown_ticks, None)
        });
    }
    if let Err(reason) = ended {
        round.world.rollback(savepoint);
        refuse(round, intent, gate::Refusal::new(intent, reason));
        return classify_landing(reason);
    }
    let landing = land(round, intent, rule, expansion);
    if !matches!(landing, Landing::Landed) {
        round.world.rollback(savepoint);
    }
    landing
}

fn count_act(round: &mut round::Round<'_>, intent: &Intent) -> Result<(), Reason> {
    let actor_id = intent.actor_id.as_ref().ok_or(Reason::UnknownId)?;
    let round_index = round.world.round_index;
    let entity_id = entity::Id::Actor(actor_id.clone());
    (round.world.get_mut::<component::Act>(&entity_id)).count(round_index, round.presence.players)
}

/// A refusal over the key budget spends the round's keys; any other refuses only this intent.
fn classify_landing(reason: Reason) -> Landing {
    if reason == Reason::Budget {
        Landing::OverBudget
    } else {
        Landing::Refused
    }
}

/// The one landing for a rule's effects: an action's end or a change rule. Under one
/// savepoint it writes each effect. A failed write rolls back and refuses the intent;
/// otherwise the effects and the rolls are kept and the rule takes its `Rule` step. The
/// expansion's `Cause` decides the steps and who gets a refusal.
pub(crate) fn land(
    round: &mut round::Round<'_>,
    intent: &Intent,
    rule: &Rule,
    expansion: Expansion,
) -> Landing {
    let cause = expansion.cause;
    let savepoint = round.world.build_savepoint();
    let written = expansion.effects.iter().try_for_each(|effect| {
        effect
            .clone()
            .apply(round.defs, &mut round.world, round.presence, intent)?;
        match cause {
            Cause::End => round.ledger.extra_steps.push(Step::EffectApplied),
            Cause::Trigger => {}
        }
        Ok(())
    });
    if let Err(reason) = written {
        round.world.rollback(savepoint);
        let refusal = gate::Refusal::new(intent, reason);
        match cause {
            Cause::End => refuse(round, intent, refusal),
            Cause::Trigger => round.ledger.refusals.push(refusal),
        }
        return classify_landing(reason);
    }
    round.ledger.effects.extend(expansion.effects);
    round
        .ledger
        .report_roll(expansion.rolled, intent.actor_id.as_ref());
    round.ledger.reports.extend(expansion.reports);
    round.ledger.extra_steps.push(Step::Rule(rule.id.clone()));
    Landing::Landed
}

/// Add the refusal to the ledger, and report it to the actor when that is a player.
pub(crate) fn refuse(round: &mut round::Round<'_>, intent: &Intent, refusal: gate::Refusal) {
    let is_pc = |id: &ActorId| {
        let entity_id = entity::Id::Actor(id.clone());
        (round
            .world
            .reader()
            .get::<component::ControlType>(&entity_id))
        .is_pc()
    };
    if let Some(actor_id) = intent.actor_id.as_ref().filter(|id| is_pc(id)) {
        round.ledger.reports.push(roll::Report::Refused {
            actor_id: actor_id.clone(),
            refusal: refusal.clone(),
        });
    }
    round.ledger.refusals.push(refusal);
}
