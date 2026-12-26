//! What a `perceive` of one actor or one area shows the model.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::protocol::{
    self, AreaView, ExitSummary, ExitView, ItemStack, MeterView, NoteView, PackSummary,
};

/// How much of an area's or a cast member's prose a result keeps, in characters.
const PROSE_CHARS: usize = 800;

/// An actor's view as `perceive` shows it to the model: who and what is here, the exits, what the
/// viewer carries and has equipped, what keeps it busy, an NPC's notes (a player's view has none),
/// and the prose of the area and of the viewer and everyone it sees, each cut at
/// `PROSE_CHARS`.
#[derive(Serialize)]
pub(super) struct ActorReply {
    #[serde(rename = "viewer")]
    viewer_id: String,
    #[serde(rename = "area")]
    area_id: String,
    #[serde(rename = "visible_actors")]
    visible_actor_ids: Vec<String>,
    exits: Vec<ExitSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<Vec<Note>>,
    meters: Vec<MeterView>,
    area_items: Vec<ItemStack>,
    items_carried: Vec<ItemStack>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    equipment: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    busy: String,
    #[serde(rename = "habits")]
    habit_ids: Vec<String>,
    area_description: String,
    cast: BTreeMap<String, String>,
}

impl ActorReply {
    /// `view` with the prose `pack` holds for its area and for the actors in it.
    pub(super) fn new(pack: &PackSummary, view: protocol::ActorView) -> Self {
        let cast = cut_cast(
            pack,
            std::iter::once(&view.viewer_id).chain(&view.visible_actors),
        );
        let is_npc = pack.control_types.get(&view.viewer_id) != Some(&protocol::ControlType::Pc);
        let notes = view.notes.into_iter().map(Note::from).collect();
        Self {
            area_description: cut_area_description(pack, &view.position.area_id),
            viewer_id: view.viewer_id,
            area_id: view.position.area_id,
            visible_actor_ids: view.visible_actors,
            exits: (view.position.exits.into_iter()).map(drop_ticks).collect(),
            notes: is_npc.then_some(notes),
            meters: view.meters,
            area_items: view.items,
            items_carried: view.items_carried,
            equipment: view.equipment,
            busy: view.busy,
            habit_ids: view.habits,
            cast,
        }
    }
}

/// One area as `perceive` shows it to the model: who and what is there, every exit, its meters
/// when it has any, the prose of the area and of each actor there, each cut at `PROSE_CHARS`,
/// and the area's `gm_notes` when it has some.
#[derive(Serialize)]
pub(super) struct AreaReply {
    #[serde(rename = "area")]
    area_id: String,
    #[serde(rename = "actors")]
    actor_ids: Vec<String>,
    exits: Vec<ExitSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    meters: Vec<MeterView>,
    area_items: Vec<ItemStack>,
    area_description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    gm_notes: Option<String>,
    cast: BTreeMap<String, String>,
}

impl AreaReply {
    /// `view` with the prose `pack` holds for the area and for the actors in it, and the
    /// area's `gm_notes`.
    pub(super) fn new(pack: &PackSummary, view: AreaView) -> Self {
        Self {
            area_description: cut_area_description(pack, &view.area_id),
            gm_notes: view.gm_notes,
            cast: cut_cast(pack, &view.actor_ids),
            area_id: view.area_id,
            actor_ids: view.actor_ids,
            exits: view.exits,
            meters: view.meters,
            area_items: view.items,
        }
    }
}

/// The first `PROSE_CHARS` characters of `prose`.
fn cut_prose(prose: &str) -> String {
    prose.chars().take(PROSE_CHARS).collect()
}

/// The prose `pack` holds for the area `area_id`, cut, or empty when it has none, as for a
/// walker's path.
fn cut_area_description(pack: &PackSummary, area_id: &str) -> String {
    (pack.areas.get(area_id)).map_or(String::new(), |prose| cut_prose(prose))
}

/// The prose `pack` holds for each of `actor_ids`, cut, by actor id.
fn cut_cast<'id>(
    pack: &PackSummary,
    actor_ids: impl IntoIterator<Item = &'id String>,
) -> BTreeMap<String, String> {
    (actor_ids.into_iter())
        .filter_map(|id| Some((id.clone(), cut_prose(pack.cast.get(id)?))))
        .collect()
}

/// `exit` without its ticks, as every perceive result writes exits.
fn drop_ticks(exit: ExitView) -> ExitSummary {
    ExitSummary {
        path_id: exit.path_id,
        name: exit.name,
        area_id: exit.area_id,
        area_name: exit.area_name,
        locked: exit.locked,
    }
}

/// One note the viewer reads in a perceive result: who it is for, where it lies when it lies
/// in an area, and its text.
#[derive(Serialize)]
struct Note {
    #[serde(rename = "to")]
    to_ids: Vec<String>,
    #[serde(rename = "area", skip_serializing_if = "Option::is_none")]
    area_id: Option<String>,
    text: String,
}

impl From<NoteView> for Note {
    fn from(note: NoteView) -> Self {
        Self {
            to_ids: note.to_ids,
            area_id: note.area_id,
            text: note.text,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::protocol::HostPayload;
    use crate::tool::emit_result;

    #[test]
    fn long_prose_is_cut_at_prose_chars() {
        let pack = PackSummary {
            areas: BTreeMap::from([("docks_shop".into(), "Y".repeat(PROSE_CHARS + 1))]),
            cast: BTreeMap::from([("aldric".into(), "Z".repeat(PROSE_CHARS + 1))]),
            ..PackSummary::default()
        };
        let view = serde_json::from_value(json!({
            "viewer": "mira", "position": {"area": "docks_shop", "name": "Docks Shop"}, "visible_actors": ["aldric", "mira"],
            "notes": [], "items": [], "habits": []
        }))
        .unwrap();
        let seen = emit_result(&pack, HostPayload::ActorView(Box::new(view)));
        for letter in ["Z", "Y"] {
            assert!(seen.contains(&letter.repeat(PROSE_CHARS)), "{seen}");
            assert!(!seen.contains(&letter.repeat(PROSE_CHARS + 1)), "{seen}");
        }
    }
}
