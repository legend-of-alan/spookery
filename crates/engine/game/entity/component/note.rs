//! The notes left in the world, each under its id, and leaving one.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::game::change::Change;
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity;
use crate::game::pack_defs::entity::{ActorId, PlaceId};
use crate::Reason;
use spookery_protocol::ChangeValue;

/// A note: who it is for, where it lies, and what it says. The world holds it under its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    #[serde(rename = "to")]
    pub to_ids: BTreeSet<ActorId>,
    #[serde(rename = "place", default, skip_serializing_if = "Option::is_none")]
    pub place_id: Option<PlaceId>,
    pub text: String,
}

impl Note {
    /// Whether the reader reads this note: it is left to them, or it lies where they stand.
    pub(crate) fn is_read_by(&self, reader_id: &ActorId, reader_place_id: Option<&str>) -> bool {
        let note_place_id = self.place_id.as_ref().map(PlaceId::as_str);
        self.to_ids.contains(reader_id)
            || (note_place_id.is_some() && note_place_id == reader_place_id)
    }
}

impl ecs::Component for Note {
    type Value = Note;
    const ID: &'static str = "note";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::World];
    component::store!(notes: ecs::Map<entity::Id, Self>);
}

impl ecs::Mut<'_, Note> {
    /// Leave `note` under `note_id`. A note id is left once: `UNKNOWN_ID` again.
    pub fn leave(&mut self, note_id: &str, note: Note) -> Result<(), Reason> {
        self.check_write()?;
        let key = (self.id.clone(), note_id.to_string());
        if self.store().contains_key(&key) {
            return Err(Reason::UnknownId);
        }
        let left = Some(ChangeValue::Bool(true));
        let reports = [Change::new(self.build_change_key(Some(note_id)), None, left).into()];
        let (notes, transaction) = self.store_mut();
        notes.set(transaction, key, Some(note), reports);
        Ok(())
    }
}
