//! Turn a rule template into effects for one intent.

use crate::ecs::component;
use crate::ecs::component::ActorLocation;
use crate::entity;
use crate::intent::Target;
use crate::pack_defs;
use crate::pack_defs::expr::Expr;
use crate::pack_defs::rule::{EffectTemplate, MoveDestination, NarrateAudience, Rule};
use crate::round::dice::Roller;
use crate::rules::context::Context;
use crate::rules::effect::{self, Effect};
use crate::rules::expr::eval::{self, Dice};
use crate::rules::meter;
use crate::rules::roll::{self, Outcome, Roll};
use crate::Reason;

/// Why a rule's effects are expanded and applied, which decides what applying them journals.
#[derive(Clone, Copy)]
pub(crate) enum Cause {
    /// An action ending, now or when its ticks pass: each effect takes an `EffectApplied`
    /// step, and a refusal is told to a player.
    End,
    /// A change rule firing, which is nobody's action: its effects take no step of their own and
    /// its refusal is told to nobody.
    Trigger,
}

/// What a rule's effects came to: the effects, the roll that picked them, the nested attempts'
/// rolls made on the way, each told to its `by` actor, and why.
pub(crate) struct Expansion {
    pub effects: Vec<Effect>,
    pub rolled: Option<Roll>,
    pub reports: Vec<roll::Report>,
    pub cause: Cause,
}

/// Roll the rule's `let:`, then its `attempt:`, then expand the lists its band picks, rolling
/// each nested attempt on the way, all on `roller`. More effects than `max_effects_per_intent` is
/// `BUDGET`.
pub(crate) fn expand(
    context: &Context,
    rule: &Rule,
    cause: Cause,
    mut roller: Roller,
) -> Result<Expansion, Reason> {
    let lets = eval::roll_lets(context, &rule.lets, &mut roller)?;
    let context = &context.bind(&lets);
    let rolled = match &rule.attempt {
        Some(attempt) => Some(attempt.roll(context, &mut roller)?),
        None => None,
    };
    let outcome = rolled.as_ref().map(|out| out.outcome);
    let mut reports = Vec::new();
    let effects = build_effects(context, rule, outcome, &mut roller, &mut reports)?;
    if effects.len() > context.defs.budget.max_effects_per_intent as usize {
        return Err(Reason::Budget);
    }
    Ok(Expansion {
        effects,
        rolled,
        reports,
        cause,
    })
}

/// The effects the rule's `do` list makes, with faces of 1 and its `let:` and nested attempts
/// rolled on them, told to nobody: their shapes are what the pick stage and habits read before
/// the round rolls.
pub(crate) fn preview(context: &Context, rule: &Rule) -> Result<Vec<Effect>, Reason> {
    let lets = eval::roll_lets(context, &rule.lets, &mut PreviewDice)?;
    let context = &context.bind(&lets);
    build_effects(context, rule, None, &mut PreviewDice, &mut Vec::new())
}

/// `do`, then the list `outcome` picks: `success`, `partial` or `miss`. `None` means the
/// rule did not roll. Each nested attempt's roll goes on `reports`.
fn build_effects(
    context: &Context,
    rule: &Rule,
    outcome: Option<Outcome>,
    dice: &mut dyn Dice,
    reports: &mut Vec<roll::Report>,
) -> Result<Vec<Effect>, Reason> {
    let picked =
        outcome.map(|outcome| select_list(outcome, &rule.success, &rule.partial, &rule.miss));
    let mut effects = Vec::new();
    for template in rule.do_.iter().chain(picked.into_iter().flatten()) {
        push_effects(context, template, &mut effects, reports, dice)?;
    }
    Ok(effects)
}

/// The list `outcome` picks.
fn select_list<'d>(
    outcome: Outcome,
    success: &'d [EffectTemplate],
    partial: &'d [EffectTemplate],
    miss: &'d [EffectTemplate],
) -> &'d [EffectTemplate] {
    match outcome {
        Outcome::Success => success,
        Outcome::Partial => partial,
        Outcome::Miss => miss,
    }
}

fn push_effects(
    context: &Context,
    template: &EffectTemplate,
    effects: &mut Vec<Effect>,
    reports: &mut Vec<roll::Report>,
    dice: &mut dyn Dice,
) -> Result<(), Reason> {
    let (world, intent) = (context.world, context.intent);
    match template {
        EffectTemplate::Flag { of, id, value } => {
            let kind = effect::Kind::Flag {
                entity_id: of.resolve_entity_id(context)?,
                flag_id: id.clone(),
                value: *value,
            };
            effects.push(Effect::new(intent.actor_id.as_ref(), &intent.id, kind));
        }
        EffectTemplate::Modifier { to, id, add, ticks } => {
            effects.push(Effect::new(
                intent.actor_id.as_ref(),
                &intent.id,
                effect::Kind::Modifier {
                    actor_id: to.resolve_actor_id(context)?.clone(),
                    id: id.clone(),
                    add: eval::roll_number(context, add, dice)?,
                    ticks: (u64::try_from(eval::roll_number(context, ticks, dice)?).ok())
                        .filter(|ticks| *ticks >= 1)
                        .ok_or(Reason::OutOfRange)?,
                },
            ));
        }
        EffectTemplate::Move { to, teleport } => {
            let place_id = match to {
                MoveDestination::Via(via) => {
                    let exit = crate::rules::travel::find_exit_via(context, via)?;
                    exit.ok_or(Reason::Schema)?.to_place_id().clone()
                }
                MoveDestination::Place(id) if *teleport => id.as_str().into(),
                MoveDestination::Target if *teleport => match &intent.target {
                    Target::Place(id) => id.clone(),
                    _ => return Err(Reason::Schema),
                },
                MoveDestination::Place(_) | MoveDestination::Target => {
                    return Err(Reason::NotInSpec)
                }
            };
            effects.push(build_move_effect(context, ActorLocation::Place(place_id))?);
        }
        EffectTemplate::Meter { of, id, add, set } => {
            let entity_id = of.resolve_entity_id(context)?;
            let write =
                eval_meter_offset(context, &entity_id, id, add.as_ref(), set.as_ref(), dice)?;
            effects.push(Effect::new(
                intent.actor_id.as_ref(),
                &intent.id,
                effect::Kind::Meter {
                    entity_id,
                    meter_id: id.clone(),
                    write,
                },
            ));
        }
        EffectTemplate::Item { of, id, add, max } => {
            let item_id = context.resolve_item_id(id)?;
            let (actor_id, place_id) = match of.resolve_entity_id(context)? {
                entity::Id::Actor(id) => (Some(id), None),
                entity::Id::Place(id) => (None, Some(id)),
                entity::Id::Path(_) | entity::Id::Story(_) | entity::Id::Global => {
                    return Err(Reason::Schema)
                }
            };
            effects.push(Effect::new(
                intent.actor_id.as_ref(),
                &intent.id,
                effect::Kind::Item {
                    actor_id,
                    place_id,
                    id: item_id,
                    delta: eval::roll_number(context, add, dice)?,
                    max: (max.as_ref())
                        .map(|max| eval::roll_number(context, max, dice))
                        .transpose()?,
                },
            ));
        }
        EffectTemplate::Wield { subject, id } => {
            let actor_id = subject.resolve_actor_id(context)?.clone();
            effects.push(Effect::new(
                intent.actor_id.as_ref(),
                &intent.id,
                effect::Kind::Wield {
                    actor_id,
                    id: context.resolve_item_id(id)?,
                },
            ));
        }
        EffectTemplate::Unwield { subject } => {
            let actor_id = subject.resolve_actor_id(context)?.clone();
            effects.push(Effect::new(
                intent.actor_id.as_ref(),
                &intent.id,
                effect::Kind::Unwield { actor_id },
            ));
        }
        EffectTemplate::Note {
            id,
            to_ids,
            place_id,
            text,
        } => {
            effects.push(Effect::new(
                intent.actor_id.as_ref(),
                &intent.id,
                effect::Kind::Note {
                    note_id: id.clone(),
                    to_ids: to_ids.clone(),
                    place_id: place_id.clone(),
                    text: text.clone(),
                },
            ));
        }
        EffectTemplate::Narrate { to, text } => {
            let to_ids = match to {
                NarrateAudience::Here => world.list_actors_at(context.resolve_actor_place_id()?),
                NarrateAudience::Self_ => {
                    vec![pack_defs::grammar::Actor::Self_
                        .resolve_actor_id(context)?
                        .clone()]
                }
                NarrateAudience::Actors(ids) => ids.clone(),
                NarrateAudience::Present => context.presence.actors_present.clone(),
            };
            effects.push(Effect::new(
                intent.actor_id.as_ref(),
                &intent.id,
                effect::Kind::Narrate {
                    to_ids,
                    text: text.clone(),
                },
            ));
        }
        EffectTemplate::Memory { to, text } => {
            let actor_id = to.resolve_actor_id(context)?.clone();
            effects.push(Effect::new(
                intent.actor_id.as_ref(),
                &intent.id,
                effect::Kind::Memory {
                    actor_id,
                    tags: Vec::new(),
                    text: text.clone(),
                },
            ));
        }
        EffectTemplate::Attempt {
            by,
            attempt,
            success,
            partial,
            miss,
        } => {
            let actor_id = by.resolve_actor_id(context)?.clone();
            let roll = attempt.roll(context, dice)?;
            let picked_templates = select_list(roll.outcome, success, partial, miss);
            reports.push(roll::Report::Rolled { actor_id, roll });
            for template in picked_templates {
                push_effects(context, template, effects, reports, dice)?;
            }
        }
    }
    Ok(())
}

fn eval_meter_offset(
    context: &Context,
    entity_id: &entity::Id,
    meter_id: &str,
    add: Option<&Expr>,
    set: Option<&Expr>,
    dice: &mut dyn Dice,
) -> Result<component::meter::Write, Reason> {
    if let Some(expr) = add {
        return Ok(component::meter::Write::Offset(eval::roll_number(
            context, expr, dice,
        )?));
    }
    let desired = eval::roll_number(context, set.ok_or(Reason::Schema)?, dice)?;
    let current = meter::read_value(context.defs, context.world, entity_id, meter_id)?;
    Ok(component::meter::Write::Offset(
        desired.checked_sub(current).ok_or(Reason::OutOfRange)?,
    ))
}

fn build_move_effect(context: &Context, to: ActorLocation) -> Result<Effect, Reason> {
    let intent = context.intent;
    let actor_id = pack_defs::grammar::Actor::Self_
        .resolve_actor_id(context)?
        .clone();
    let from = context
        .world
        .actors()
        .get::<component::Place>(&actor_id)
        .get();
    let from = from.ok_or(Reason::UnknownId)?.clone();
    Ok(Effect::new(
        intent.actor_id.as_ref(),
        &intent.id,
        effect::Kind::Move {
            actor_id,
            from,
            to,
            arrived_at: None,
        },
    ))
}

/// Faces of 1, and no journal line. A preview only needs the effect shape.
/// The round rolls the real faces when it applies the intent.
struct PreviewDice;

impl Dice for PreviewDice {
    fn start(&mut self) {}

    fn draw(&mut self, count: u32, _sides: u32) -> Result<Vec<u32>, Reason> {
        Ok(vec![1; count as usize])
    }

    fn push_line(&mut self, _text: String) {}
}
