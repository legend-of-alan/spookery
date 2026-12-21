//! What runtime code reads from the pack's defs: the verbs, the pack summary and a name.

use std::collections::BTreeSet;

use spookery_protocol::{MenuRow, PackSummary};

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs;
use crate::game::pack_defs::entity;
use crate::game::pack_defs::rule::{Scope, TargetKind};
use crate::game::pack_defs::PackDefs;
use crate::game::Save;

impl PackDefs {
    /// Every verb some rule names, sorted, once each.
    pub(crate) fn list_verb_ids(&self) -> Vec<String> {
        let verb_ids: BTreeSet<&str> = self
            .rules
            .iter()
            .filter_map(|rule| match &rule.kind {
                pack_defs::rule::Kind::Verb { verb_id, .. } => Some(verb_id.as_str()),
                _ => None,
            })
            .collect();
        verb_ids.into_iter().map(str::to_string).collect()
    }

    /// The GM's summary of the pack: what exists in `world`, and the verbs and habits that apply
    /// there.
    pub(crate) fn build_summary(&self, world: &ecs::World<Save>) -> PackSummary {
        let reader = world.reader();
        let menu = self
            .rules
            .iter()
            .filter(|rule| rule.scope.exists(reader))
            .filter_map(|rule| match &rule.kind {
                pack_defs::rule::Kind::Verb { verb_id, target }
                    if matches!(rule.scope, Scope::Verb) =>
                {
                    Some((verb_id.clone(), "verb", target.as_str()))
                }
                pack_defs::rule::Kind::Habit => {
                    Some((rule.local_id.clone(), "habit", TargetKind::None.as_str()))
                }
                _ => None,
            })
            .map(|(id, kind, target)| MenuRow {
                id,
                kind: kind.to_string(),
                target: target.to_string(),
            })
            .collect();
        let control_types = (reader.query::<&component::ControlType>().iter())
            .filter_map(|(id, control_type)| Some((id.to_string(), control_type.get()?.into())))
            .collect();
        let truncate = |text: &str| text.chars().take(800).collect();
        let list_places = || {
            (reader.entity_ids().iter()).filter_map(|id| match id {
                entity::Id::Place(id) => Some((id.to_string(), self.places.get(id)?)),
                _ => None,
            })
        };
        let places = list_places()
            .map(|(id, def)| (id, truncate(&def.body)))
            .collect();
        let gm_notes = list_places()
            .filter(|(_, def)| !def.gm_notes.is_empty())
            .map(|(id, def)| (id, truncate(&def.gm_notes)))
            .collect();
        let cast = (reader.entity_ids().iter())
            .filter_map(|id| match id {
                entity::Id::Actor(id) => Some((id.to_string(), truncate(&self.cast.get(id)?.body))),
                _ => None,
            })
            .collect();
        PackSummary {
            menu,
            control_types,
            places,
            cast,
            gm_brief: self.gm_brief.clone(),
            gm_notes,
        }
    }

    /// The name a player reads for the cast member, place, item or story `id`, or `None` when
    /// the pack has no such id.
    pub fn get_name(&self, id: &str) -> Option<&str> {
        let cast_name = self.cast.get(id).map(|def| &def.name);
        let get_place_name = || self.places.get(id).map(|def| &def.name);
        let get_item_name = || self.items.get(id).map(|def| &def.name);
        let get_story_name = || self.stories.get(id).map(|def| &def.name);
        cast_name
            .or_else(get_place_name)
            .or_else(get_item_name)
            .or_else(get_story_name)
            .map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use crate::game::ecs;
    use crate::testing;

    #[test]
    fn menu_rows_keep_verbs_and_habits_and_control_types() {
        let (mut defs, save) = testing::load_docks();
        defs.cast.get_mut("mira").unwrap().body = "CAST-BODY-SENTINEL".to_string();
        let summary = defs.build_summary(&ecs::World::new(save));
        assert!(summary.menu.iter().all(|row| row.kind != "system"));
        assert!(summary
            .menu
            .iter()
            .any(|row| row.id == "travel" && row.kind == "verb" && row.target == "path"));
        assert!(summary
            .menu
            .iter()
            .any(|row| row.id == "restock_lamp_oil" && row.kind == "habit"));
        assert_eq!(
            summary.control_types.get("mira"),
            Some(&spookery_protocol::ControlType::Npc)
        );
        assert_eq!(
            summary.control_types.get("rowan"),
            Some(&spookery_protocol::ControlType::Pc)
        );
        let rendered = format!("{:?}{:?}", summary.menu, summary.control_types);
        assert!(!rendered.contains("CAST-BODY-SENTINEL"));
        assert_eq!(
            summary.cast.get("mira").map(String::as_str),
            Some("CAST-BODY-SENTINEL")
        );
    }
}
