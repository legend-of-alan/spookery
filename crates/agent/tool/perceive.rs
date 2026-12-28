//! What a `perceive` of one actor or one area shows the model.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::protocol::{
    self, AreaActor, AreaView, ExitView, ItemStack, MeterView, NoteView, PackSummary, Rotation,
};

/// How much of an area's or a cast member's prose a result keeps, in characters.
const PROSE_CHARS: usize = 800;

/// An actor's view as `perceive` shows it to the model: where it stands, who and what is here, the
/// exits, what the viewer carries and has equipped, what keeps it busy, an NPC's notes (a player's
/// view has none), and the prose of the area and of the viewer and everyone it sees, each cut at
/// `PROSE_CHARS`.
#[derive(Serialize)]
pub(super) struct ActorReply {
    #[serde(rename = "viewer")]
    viewer_id: String,
    #[serde(rename = "area")]
    area_id: String,
    position: [i32; 3],
    rotation: Rotation,
    actors: Vec<AreaActor>,
    exits: Vec<ExitView>,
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
        let cast = cut_cast(pack, &view.actors);
        let is_npc = pack.control_types.get(&view.viewer_id) != Some(&protocol::ControlType::Pc);
        let notes = view.notes.into_iter().map(Note::from).collect();
        Self {
            area_description: cut_area_description(pack, &view.area.area_id),
            viewer_id: view.viewer_id,
            area_id: view.area.area_id,
            position: view.position,
            rotation: view.rotation,
            actors: view.actors,
            exits: view.area.exits,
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
    actors: Vec<AreaActor>,
    exits: Vec<ExitView>,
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
            cast: cut_cast(pack, &view.actors),
            area_id: view.area_id,
            actors: view.actors,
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

/// The prose `pack` holds for the area `area_id`, cut, or empty when it has none.
fn cut_area_description(pack: &PackSummary, area_id: &str) -> String {
    (pack.areas.get(area_id)).map_or(String::new(), |prose| cut_prose(prose))
}

/// The prose `pack` holds for each of `actors`, cut, by actor id.
fn cut_cast(pack: &PackSummary, actors: &[AreaActor]) -> BTreeMap<String, String> {
    (actors.iter())
        .filter_map(|actor| Some((actor.id.clone(), cut_prose(pack.cast.get(&actor.id)?))))
        .collect()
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
            "viewer": "mira", "area": {"area": "docks_shop", "name": "Docks Shop"},
            "position": [0, 0, 0], "rotation": "s",
            "actors": [{"id": "aldric", "name": "Aldric", "position": [1, 0, 0], "rotation": "s"}],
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
