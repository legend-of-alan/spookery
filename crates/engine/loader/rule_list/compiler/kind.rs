//! Compiles a rule's kind: a habit, a verb and its target, or the change it watches.

use spookery_protocol::{is_built_in, Role, HOLD_VERB_ID};

use crate::game::pack_defs;
use crate::game::pack_defs::rule::{ChangeWatch, Scope, TargetKind};
use crate::loader::rule_list::schema::{ChangeYaml, WhenYaml};

pub(super) fn compile(yaml: &WhenYaml, scope: &Scope) -> Result<pack_defs::rule::Kind, String> {
    match yaml {
        WhenYaml::Word(word) if word == "habit" => Ok(pack_defs::rule::Kind::Habit),
        WhenYaml::Word(word) => Err(format!("when '{word}' is not habit")),
        WhenYaml::Map(map) => match (&map.verb_id, &map.change) {
            (Some(verb_id), None) => {
                if verb_id.is_empty() {
                    return Err("verb is empty".to_string());
                }
                if is_built_in(Role::Pc, verb_id) {
                    return Err(format!(
                        "verb '{verb_id}' is a built-in command; give the rule another verb"
                    ));
                }
                if verb_id == HOLD_VERB_ID {
                    return Err(format!(
                        "verb '{verb_id}' is the GM's hold; give the rule another verb"
                    ));
                }
                let target = match map.target.as_deref() {
                    None | Some("none") => TargetKind::None,
                    Some("actor") => TargetKind::Actor,
                    Some("area") => TargetKind::Area,
                    Some("exit") => TargetKind::Exit,
                    Some("tile") => TargetKind::Tile,
                    Some("item") => TargetKind::Item,
                    Some(other) => return Err(format!("target '{other}' is not a target kind")),
                };
                Ok(pack_defs::rule::Kind::Verb {
                    verb_id: verb_id.clone(),
                    target,
                })
            }
            (None, Some(change)) => {
                compile_change_watch(change, scope).map(pack_defs::rule::Kind::Change)
            }
            _ => Err("when needs one of verb or change".to_string()),
        },
    }
}

/// The one watch in `yaml`, with `here` on an area rule read as that area's id.
fn compile_change_watch(yaml: &ChangeYaml, scope: &Scope) -> Result<ChangeWatch, String> {
    let watched_ids = [
        &yaml.arrive_area_id,
        &yaml.leave_area_id,
        &yaml.meter_id,
        &yaml.flag_id,
        &yaml.item_id,
    ];
    if watched_ids.into_iter().flatten().count() > 1 {
        return Err("a change watches only one of arrive, leave, meter, flag, or item".to_string());
    }
    let here_id = match scope {
        Scope::Area(id) => Some(id.as_str()),
        _ => None,
    };
    let subject = match yaml.subject.as_deref() {
        None | Some("any") => pack_defs::grammar::Subject::Any,
        Some("pc") => pack_defs::grammar::Subject::Pc,
        Some("npc") => pack_defs::grammar::Subject::Npc,
        Some(actor_id) => pack_defs::grammar::Subject::Id(actor_id.to_string()),
    };
    if let Some(area_id) = &yaml.arrive_area_id {
        let area_id = here_id.filter(|_| area_id == "here").unwrap_or(area_id);
        return Ok(ChangeWatch::Arrive {
            area_id: area_id.to_string(),
            subject,
        });
    }
    if let Some(area_id) = &yaml.leave_area_id {
        let area_id = here_id.filter(|_| area_id == "here").unwrap_or(area_id);
        return Ok(ChangeWatch::Leave {
            area_id: area_id.to_string(),
            subject,
        });
    }
    if let Some(id) = &yaml.meter_id {
        let crosses = yaml
            .crosses
            .as_deref()
            .ok_or_else(|| "a meter change needs crosses".to_string())?;
        let (op, bound) = parse_crosses(crosses)?;
        return Ok(ChangeWatch::Meter {
            id: id.clone(),
            op,
            bound,
        });
    }
    if let Some(id) = &yaml.flag_id {
        let becomes = yaml
            .becomes
            .ok_or_else(|| "a flag change needs becomes".to_string())?;
        return Ok(ChangeWatch::Flag {
            id: id.clone(),
            becomes,
        });
    }
    if let Some(id) = &yaml.item_id {
        let gained = match (yaml.gained, yaml.lost) {
            (Some(true), _) => true,
            (_, Some(true)) => false,
            _ => return Err("an item change needs gained or lost".to_string()),
        };
        return Ok(ChangeWatch::Item {
            id: id.clone(),
            gained,
        });
    }
    Err("a change needs arrive, leave, meter, flag, or item".to_string())
}

fn parse_crosses(text: &str) -> Result<(pack_defs::cond::Op, i64), String> {
    let text = text.trim();
    let split = text.find(|ch| !matches!(ch, '<' | '=' | '>'));
    let (op, bound) = text.split_at(split.unwrap_or(text.len()));
    pack_defs::cond::Op::parse(op)
        .zip(bound.trim().parse::<i64>().ok())
        .ok_or_else(|| format!("crosses '{text}' needs an operator and a number"))
}
