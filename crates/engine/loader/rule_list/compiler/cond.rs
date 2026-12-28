//! Compiles the conds of an `if:`.

use serde_saphyr::Spanned;
use spookery_protocol::CollisionLayer;

use crate::game::pack_defs;
use crate::game::pack_defs::cond::Cond;
use crate::game::pack_defs::expr::Expr;
use crate::loader::refusal::CompileError;
use crate::loader::rule_list::schema::{CondYaml, IfYaml};

use super::{compile_expr_without_dice, parse_actor, parse_object};

/// The conds of one `if:`.
pub(super) fn compile_list(yaml: &IfYaml) -> Result<Vec<Cond>, CompileError> {
    match yaml {
        IfYaml::List(list) => list.iter().map(compile).collect(),
        IfYaml::One(one) => Ok(vec![compile(one)?]),
    }
}

pub(in crate::loader) fn compile(yaml: &CondYaml) -> Result<Cond, CompileError> {
    Ok(match yaml {
        CondYaml::HasItem(item) => Cond::HasItem {
            subject: parse_actor(&item.subject)?,
            id: item.id.clone(),
            count: (item.count.as_ref()).map_or(Ok(Expr::Num(1)), compile_expr_without_dice)?,
        },
        CondYaml::Meter(meter) => Cond::Meter {
            of: parse_object(&meter.of)?,
            id: meter.id.clone(),
            op: parse_op(&meter.op)?,
            value: compile_expr_without_dice(&meter.value)?,
        },
        CondYaml::Flag(flag) => Cond::Flag {
            of: parse_object(&flag.of)?,
            id: flag.id.clone(),
            is: flag.is_,
        },
        CondYaml::At(at) => Cond::At {
            subject: parse_actor(&at.subject)?,
            area_id: at.area_id.clone(),
        },
        CondYaml::Cycle(cycle) => {
            let from = compile_expr_without_dice(&cycle.from)?;
            let to = compile_expr_without_dice(&cycle.to)?;
            if from.eval_constant().is_some() && from.eval_constant() == to.eval_constant() {
                return Err("cycle needs from and to that differ".into());
            }
            Cond::Cycle {
                id: cycle.id.clone(),
                from,
                to,
            }
        }
        CondYaml::Players(players) => Cond::Players {
            op: parse_op(&players.op)?,
            value: compile_expr_without_dice(&players.value)?,
        },
        CondYaml::NoteExists(id) => Cond::NoteExists(id.clone()),
        CondYaml::Equipped(equipment) => Cond::Equipped {
            subject: parse_actor(&equipment.subject)?,
            id: equipment.id.clone(),
        },
        CondYaml::TileTag(tile_tag) => {
            let of = parse_actor_or(tile_tag.of.as_ref(), pack_defs::grammar::Actor::Self_)?;
            if matches!(of, pack_defs::grammar::Actor::Id(_)) {
                return Err("tile_tag reads the tile of self or target only".into());
            }
            Cond::TileTag {
                of,
                tag: tile_tag.tag.clone(),
            }
        }
        CondYaml::Within(within) => Cond::Within {
            from: parse_actor_or(within.from.as_ref(), pack_defs::grammar::Actor::Self_)?,
            to: parse_actor_or(within.to.as_ref(), pack_defs::grammar::Actor::Target)?,
            max_tiles: compile_expr_without_dice(&within.tiles)?,
        },
        CondYaml::LineClear(line_clear) => {
            if line_clear.layer == CollisionLayer::Movement {
                return Err("line_clear reads layer sight or projectiles, not movement".into());
            }
            Cond::LineClear {
                from: parse_actor_or(line_clear.from.as_ref(), pack_defs::grammar::Actor::Self_)?,
                to: parse_actor_or(line_clear.to.as_ref(), pack_defs::grammar::Actor::Target)?,
                layer: line_clear.layer,
            }
        }
        CondYaml::All(all) => Cond::All(all.iter().map(compile).collect::<Result<_, _>>()?),
        CondYaml::Any(any) => Cond::Any(any.iter().map(compile).collect::<Result<_, _>>()?),
        CondYaml::Not(not) => Cond::Not(Box::new(compile(not)?)),
    })
}

/// The actor `yaml` names, or `default_actor` when it is left out.
fn parse_actor_or(
    yaml: Option<&Spanned<String>>,
    default_actor: pack_defs::grammar::Actor,
) -> Result<pack_defs::grammar::Actor, CompileError> {
    yaml.map_or(Ok(default_actor), parse_actor)
}

fn parse_op(word: &str) -> Result<pack_defs::cond::Op, String> {
    pack_defs::cond::Op::parse(word)
        .ok_or_else(|| format!("op '{word}' is not <, <=, ==, >=, or >"))
}
