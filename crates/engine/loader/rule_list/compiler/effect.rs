//! Compiles the effects of a rule's effect lists.

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::rule::{
    EffectTemplate, MoveTemplate, ShowAudience, TeleportDestination,
};
use crate::loader::refusal::{build_file_location, CompileError, Diagnostics, FileText};
use crate::loader::rule_list::schema::{EffectYaml, MoveYaml};

use super::{check_flag_id, check_note, compile_attempt, compile_expr, parse_actor, parse_object};

/// The effect templates of one effect list, with a diagnostic for each effect that is refused.
pub(super) fn compile_list(
    file: &str,
    list: &[EffectYaml],
) -> Result<Vec<EffectTemplate>, Vec<Diagnostic>> {
    let file_text = FileText::without_text(file);
    let mut diagnostics = Diagnostics::default();
    let templates = (list.iter())
        .filter_map(|yaml| match compile(yaml) {
            Ok(template) => Some(template),
            Err(error) => {
                diagnostics.push(file_text.refuse_error("", error));
                None
            }
        })
        .collect();
    diagnostics.into_result(templates)
}

fn compile(yaml: &EffectYaml) -> Result<EffectTemplate, CompileError> {
    Ok(match yaml {
        EffectYaml::Meter(meter) if meter.add.is_some() == meter.set.is_some() => {
            return Err("a meter effect needs add or set, not both".into());
        }
        EffectYaml::Meter(meter) => EffectTemplate::Meter {
            of: parse_object(&meter.of)?,
            id: meter.id.clone(),
            add: meter.add.as_ref().map(compile_expr).transpose()?,
            set: meter.set.as_ref().map(compile_expr).transpose()?,
        },
        EffectYaml::Flag(flag) => {
            check_flag_id(&flag.id)?;
            EffectTemplate::Flag {
                of: parse_object(&flag.of)?,
                id: flag.id.clone(),
                value: flag.value,
            }
        }
        EffectYaml::Modifier(modifier) => {
            let ticks = compile_expr(&modifier.ticks)?;
            if ticks.eval_constant().is_some_and(|ticks| ticks < 1) {
                return Err(
                    "a modifier effect has ticks below 1, so set ticks to 1 or more".into(),
                );
            }
            EffectTemplate::Modifier {
                to: parse_actor(&modifier.to)?,
                id: modifier.id.clone(),
                add: compile_expr(&modifier.add)?,
                ticks,
            }
        }
        EffectYaml::Move(yaml) => EffectTemplate::Move(compile_move(yaml)?),
        EffectYaml::Note(note) => {
            check_note(note)?;
            EffectTemplate::Note {
                id: note.id.clone(),
                to_ids: note.to_ids.clone(),
                area_id: note.area_id.clone(),
                text: note.text.clone(),
            }
        }
        EffectYaml::Show(show) => EffectTemplate::Show {
            to: match show.to.as_deref() {
                Some("here") => ShowAudience::Here,
                Some("self") => ShowAudience::Self_,
                Some(actor_id) => ShowAudience::Actors(vec![actor_id.into()]),
                None => ShowAudience::Present,
            },
            text: show.text.clone(),
        },
        EffectYaml::Memory(memory) => EffectTemplate::Memory {
            to: parse_actor(&memory.to)?,
            text: memory.text.clone(),
        },
        EffectYaml::Item(item) => {
            let of = parse_object(&item.of)?;
            let is_named_area = matches!(of, pack_defs::grammar::Object::Area(_));
            if is_named_area != item.position.is_some() {
                return Err(CompileError {
                    message: match is_named_area {
                        true => "an item effect of an area needs tile: [x, y]".into(),
                        false => "an item effect takes tile only with of: area:<id>".into(),
                    },
                    file_location: build_file_location(&item.of),
                });
            }
            EffectTemplate::Item {
                of,
                position: item.position,
                id: item.id.clone(),
                add: compile_expr(&item.add)?,
                max: item.max.as_ref().map(compile_expr).transpose()?,
            }
        }
        EffectYaml::Equip(equipment) => EffectTemplate::Equip {
            subject: parse_actor(&equipment.subject)?,
            id: equipment.id.clone(),
        },
        EffectYaml::Unequip(equipment) => EffectTemplate::Unequip {
            subject: parse_actor(&equipment.subject)?,
            id: equipment.id.clone(),
        },
        EffectYaml::Attempt(attempt) => {
            let compile_nested_list =
                |list: &[EffectYaml]| list.iter().map(compile).collect::<Result<Vec<_>, _>>();
            EffectTemplate::Attempt {
                by: match &attempt.by {
                    Some(by) => parse_actor(by)?,
                    None => pack_defs::grammar::Actor::Self_,
                },
                attempt: compile_attempt(
                    &attempt.total,
                    &attempt.success_at,
                    attempt.partial_at.as_ref(),
                )?,
                success: compile_nested_list(&attempt.success)?,
                partial: compile_nested_list(&attempt.partial)?,
                miss: compile_nested_list(&attempt.miss)?,
            }
        }
    })
}

/// The one way `yaml` moves its actor. `via` takes an exit, a plain `to` steps onto a tile, and
/// only a teleport names an area, a position or a rotation.
fn compile_move(yaml: &MoveYaml) -> Result<MoveTemplate, CompileError> {
    let has_position_or_rotation = yaml.position.is_some() || yaml.rotation.is_some();
    let to = match (yaml.to.as_deref(), yaml.via.as_deref()) {
        (None, Some("target")) if yaml.teleport || has_position_or_rotation => {
            return Err("a move via an exit takes no teleport, position or rotation".into());
        }
        (None, Some("target")) => return Ok(MoveTemplate::Exit),
        (None, Some(_)) => return Err("move via takes only target, the exit the verb names".into()),
        (Some(to), None) => to,
        _ => return Err("move needs one of to or via".into()),
    };
    match (to, yaml.position) {
        ("target", _) if !yaml.teleport && !has_position_or_rotation => {
            return Ok(MoveTemplate::Step)
        }
        _ if !yaml.teleport => {
            return Err(
                "a move with no teleport takes only to: target, the tile to step on".into(),
            );
        }
        ("target", Some(_)) => {
            return Err("a teleport to target takes no position; target is the tile".into());
        }
        ("here", None) => return Err("a teleport to here needs position".into()),
        _ => {}
    }
    Ok(MoveTemplate::Teleport {
        to: match (to, yaml.position) {
            ("target", _) => TeleportDestination::Target,
            ("here", Some(position)) => TeleportDestination::Here(position),
            (area_id, position) => TeleportDestination::Area(area_id.into(), position),
        },
        rotation: yaml.rotation,
    })
}
