//! What a `perceive` of one actor or one place shows the model.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::protocol::{
    self, ExitSummary, ExitView, ItemStack, MeterView, NoteView, PackSummary, PlaceView,
};

/// How much of a place's or a cast member's prose a result keeps, in characters.
const BODY_CHARS: usize = 800;

/// An actor's view as `perceive` shows it to the model: who and what is here, the exits, what the
/// viewer carries and wields, what keeps it busy, an NPC's notes (a player's view has none),
/// and the prose of the place and of the viewer and everyone it sees, each cut at
/// `BODY_CHARS`.
#[derive(Serialize)]
pub(super) struct ActorReply {
    #[serde(rename = "viewer")]
    viewer_id: String,
    #[serde(rename = "place")]
    place_id: String,
    #[serde(rename = "visible_actors")]
    visible_actor_ids: Vec<String>,
    exits: Vec<ExitSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<Vec<Note>>,
    meters: Vec<MeterView>,
    place_items: Vec<ItemStack>,
    items_carried: Vec<ItemStack>,
    #[serde(rename = "wielded_item", skip_serializing_if = "Option::is_none")]
    wielded_item_id: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    busy: String,
    #[serde(rename = "habits")]
    habit_ids: Vec<String>,
    place_body: String,
    cast: BTreeMap<String, String>,
}

impl ActorReply {
    /// `view` with the prose `pack` holds for its place and for the actors in it.
    pub(super) fn new(pack: &PackSummary, view: protocol::ActorView) -> Self {
        let cast = cut_cast(
            pack,
            std::iter::once(&view.viewer_id).chain(&view.visible_actors),
        );
        let is_npc = pack.control_types.get(&view.viewer_id) != Some(&protocol::ControlType::Pc);
        let notes = view.notes.into_iter().map(Note::from).collect();
        Self {
            place_body: cut_place_body(pack, &view.position.place_id),
            viewer_id: view.viewer_id,
            place_id: view.position.place_id,
            visible_actor_ids: view.visible_actors,
            exits: (view.position.exits.into_iter()).map(drop_ticks).collect(),
            notes: is_npc.then_some(notes),
            meters: view.meters,
            place_items: view.items,
            items_carried: view.items_carried,
            wielded_item_id: view.wielded_item_id,
            busy: view.busy,
            habit_ids: view.habits,
            cast,
        }
    }
}

/// One place as `perceive` shows it to the model: who and what is there, every exit, its meters
/// when it has any, the prose of the place and of each actor there, each cut at `BODY_CHARS`,
/// and the place's `gm_notes` when it has some.
#[derive(Serialize)]
pub(super) struct PlaceReply {
    #[serde(rename = "place")]
    place_id: String,
    #[serde(rename = "actors")]
    actor_ids: Vec<String>,
    exits: Vec<ExitSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    meters: Vec<MeterView>,
    place_items: Vec<ItemStack>,
    place_body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    gm_notes: Option<String>,
    cast: BTreeMap<String, String>,
}

impl PlaceReply {
    /// `view` with the prose and `gm_notes` `pack` holds for the place, and the prose it holds
    /// for the actors in it.
    pub(super) fn new(pack: &PackSummary, view: PlaceView) -> Self {
        Self {
            place_body: cut_place_body(pack, &view.place_id),
            gm_notes: pack.gm_notes.get(&view.place_id).cloned(),
            cast: cut_cast(pack, &view.actor_ids),
            place_id: view.place_id,
            actor_ids: view.actor_ids,
            exits: view.exits,
            meters: view.meters,
            place_items: view.items,
        }
    }
}

/// The first `BODY_CHARS` characters of `body`.
fn cut_body(body: &str) -> String {
    body.chars().take(BODY_CHARS).collect()
}

/// The prose `pack` holds for the place `place_id`, cut, or empty when it has none, as for a
/// walker's path.
fn cut_place_body(pack: &PackSummary, place_id: &str) -> String {
    (pack.places.get(place_id)).map_or(String::new(), |body| cut_body(body))
}

/// The prose `pack` holds for each of `actor_ids`, cut, by actor id.
fn cut_cast<'id>(
    pack: &PackSummary,
    actor_ids: impl IntoIterator<Item = &'id String>,
) -> BTreeMap<String, String> {
    (actor_ids.into_iter())
        .filter_map(|id| Some((id.clone(), cut_body(pack.cast.get(id)?))))
        .collect()
}

/// `exit` without its ticks, as every perceive result writes exits.
fn drop_ticks(exit: ExitView) -> ExitSummary {
    ExitSummary {
        path_id: exit.path_id,
        name: exit.name,
        place_id: exit.place_id,
        place_name: exit.place_name,
        locked: exit.locked,
    }
}

/// One note the viewer reads in a perceive result: who it is for, where it lies when it lies
/// in a place, and its text.
#[derive(Serialize)]
struct Note {
    #[serde(rename = "to")]
    to_ids: Vec<String>,
    #[serde(rename = "place", skip_serializing_if = "Option::is_none")]
    place_id: Option<String>,
    text: String,
}

impl From<NoteView> for Note {
    fn from(note: NoteView) -> Self {
        Self {
            to_ids: note.to_ids,
            place_id: note.place_id,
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
    fn a_long_body_is_cut_at_body_chars() {
        let pack = PackSummary {
            places: BTreeMap::from([("docks_shop".into(), "Y".repeat(BODY_CHARS + 1))]),
            cast: BTreeMap::from([("aldric".into(), "Z".repeat(BODY_CHARS + 1))]),
            ..PackSummary::default()
        };
        let view = serde_json::from_value(json!({
            "viewer": "mira", "position": {"place": "docks_shop", "name": "Docks Shop"}, "visible_actors": ["aldric", "mira"],
            "notes": [], "items": [], "habits": []
        }))
        .unwrap();
        let seen = emit_result(&pack, HostPayload::ActorView(Box::new(view)));
        for letter in ["Z", "Y"] {
            assert!(seen.contains(&letter.repeat(BODY_CHARS)), "{seen}");
            assert!(!seen.contains(&letter.repeat(BODY_CHARS + 1)), "{seen}");
        }
    }
}
