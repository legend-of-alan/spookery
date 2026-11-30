//! What runtime code reads from the pack's defs: the verbs, the pack summary and a name.

use std::collections::BTreeSet;

use spookery_protocol::{MenuRow, PackSummary};

use crate::pack_defs;
use crate::pack_defs::rule::{Scope, TargetKind};
use crate::pack_defs::PackDefs;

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

    pub(crate) fn to_pack_summary(&self) -> PackSummary {
        let menu = self
            .rules
            .iter()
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
        let control_types = self
            .cast
            .iter()
            .map(|(actor_id, def)| (actor_id.to_string(), def.control_type))
            .collect();
        let clip = |body: &str| body.chars().take(800).collect();
        let places = self
            .places
            .iter()
            .map(|(place_id, def)| (place_id.to_string(), clip(&def.body)))
            .collect();
        let cast = self
            .cast
            .iter()
            .map(|(actor_id, def)| (actor_id.to_string(), clip(&def.body)))
            .collect();
        PackSummary {
            menu,
            control_types,
            places,
            cast,
            gm_notes: self.gm_notes.clone(),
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
    use std::path::Path;

    use crate::loader;

    #[test]
    fn menu_rows_keep_verbs_and_habits_and_control_types() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/packs/docks");
        let mut defs = loader::run(&root).expect("the docks defs");
        defs.cast.get_mut("mira").unwrap().body = "CAST-BODY-SENTINEL".to_string();
        let summary = defs.to_pack_summary();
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
            Some(&spookery_protocol::ControlType::PcTemplate)
        );
        let rendered = format!("{:?}{:?}", summary.menu, summary.control_types);
        assert!(!rendered.contains("CAST-BODY-SENTINEL"));
        assert_eq!(
            summary.cast.get("mira").map(String::as_str),
            Some("CAST-BODY-SENTINEL")
        );
    }
}
