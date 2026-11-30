//! The numbers in a cost, whether an actor can pay it, paying it, and how long it takes.

use crate::ecs::{self, Component as _};
use crate::game::component::{self, Meter};
use crate::game::{change, Presence, Save};
use crate::intent::Intent;
use crate::pack_defs;
use crate::pack_defs::cost::Cost;
use crate::pack_defs::expr::Expr;
use crate::pack_defs::PackDefs;
use crate::rules::context::Context;
use crate::rules::expr::eval;
use crate::rules::{gate, meter};
use crate::Reason;

impl Cost {
    /// The ticks, the meter amounts, then the item counts.
    pub(crate) fn collect_exprs(&self) -> impl Iterator<Item = &Expr> {
        let amounts = self.meters.iter().chain(&self.items).map(|(_, expr)| expr);
        std::iter::once(&self.ticks).chain(amounts)
    }
}

/// Refuse a cost the actor cannot pay as `CANT_AFFORD`, with the meter or item id as `detail`.
pub(crate) fn afford(context: &Context, cost: &Cost) -> Result<(), gate::Refusal> {
    let (world, intent) = (context.world, context.intent);
    let actor_id = intent
        .actor_id
        .as_ref()
        .ok_or_else(|| gate::Refusal::new(intent, Reason::UnknownId))?;
    let build_refusal = |missing_id: &str| gate::Refusal {
        id: intent.id.clone(),
        code: Reason::CantAfford,
        detail: Some(missing_id.to_string()),
    };
    let entity_id = pack_defs::entity::Id::Actor(actor_id.clone());
    for (meter_id, expr) in &cost.meters {
        let amount = eval::eval(context, expr).map_err(|_| build_refusal(meter_id))?;
        if amount < 0 {
            return Err(build_refusal(meter_id));
        }
        let current = meter::read_value(context.defs, world, &entity_id, meter_id)
            .map_err(|_| build_refusal(meter_id))?;
        if current < amount {
            return Err(build_refusal(meter_id));
        }
    }
    for (item_id, expr) in &cost.items {
        let amount = eval::eval(context, expr).map_err(|_| build_refusal(item_id))?;
        let count = build_item_count(amount).map_err(|_| build_refusal(item_id))?;
        let items = world.actors().get::<component::Item>(actor_id);
        if items.get(item_id).copied().unwrap_or(0) < count {
            return Err(build_refusal(item_id));
        }
    }
    Ok(())
}

fn build_item_count(amount: i64) -> Result<u32, Reason> {
    u32::try_from(amount).map_err(|_| Reason::CantAfford)
}

/// The ticks `cost` takes, read for the intent's actor. A negative count is `OUT_OF_RANGE`.
pub(crate) fn read_ticks(context: &Context, cost: &Cost) -> Result<u64, Reason> {
    u64::try_from(eval::eval(context, &cost.ticks)?).map_err(|_| Reason::OutOfRange)
}

/// Meters and items are paid at the start. Time is a duration for later completion. A meter
/// cost of 0 leaves the meter as it was and still counts against the key budget.
pub(crate) fn pay(
    defs: &PackDefs,
    world: &mut ecs::World<Save>,
    presence: &Presence,
    intent: &Intent,
    cost: &Cost,
) -> Result<(), Reason> {
    let actor_id = intent.actor_id.as_ref().ok_or(Reason::UnknownId)?;
    let entity_id = pack_defs::entity::Id::Actor(actor_id.clone());
    for (meter_id, expr) in &cost.meters {
        let context = Context::new(defs, world, presence, intent);
        let amount = eval::eval(&context, expr)?;
        if amount < 0 {
            return Err(Reason::CantAfford);
        }
        meter::shift(defs, world, &entity_id, meter_id, -amount)?;
        if amount == 0 {
            world.count_key(&change::Key::new(
                Meter::ID,
                entity_id.as_ref(),
                Some(meter_id),
            ))?;
        }
    }
    for (item_id, expr) in &cost.items {
        let context = Context::new(defs, world, presence, intent);
        let count = build_item_count(eval::eval(&context, expr)?)?;
        let delta = -i64::from(count);
        match (world.actors_mut().get_mut::<component::Item>(actor_id)).shift(item_id, delta, None)
        {
            Err(Reason::Budget) => return Err(Reason::Budget),
            Err(_) => return Err(Reason::CantAfford),
            Ok(()) => {}
        }
    }
    Ok(())
}
