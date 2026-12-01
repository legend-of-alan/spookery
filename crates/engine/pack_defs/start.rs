//! What each entity starts with: the start values that spawn copies into the save.

use std::collections::{BTreeMap, BTreeSet};

use crate::pack_defs::entity::{self, PlaceId};
use crate::pack_defs::PackDefs;

/// The start values kinds share. A cast member's `control_type` and the world's notes are on
/// their own defs.
pub(crate) struct Values<'d> {
    pub(crate) entity_id: entity::Id,
    /// `None` on a kind that has no place.
    pub(crate) place_id: Option<&'d PlaceId>,
    pub(crate) flag_ids: &'d [String],
    /// `None` on a kind that carries no items.
    pub(crate) item_counts: Option<&'d BTreeMap<String, u32>>,
    pub(crate) meter_bases: &'d BTreeMap<String, i64>,
}

impl PackDefs {
    /// The start values of every cast member, place, path and story, and of the world.
    pub(crate) fn list_start_values(&self) -> impl Iterator<Item = Values<'_>> {
        let cast = self.cast.iter().map(|(id, def)| Values {
            entity_id: entity::Id::Actor(id.clone()),
            flag_ids: &def.flag_ids,
            place_id: Some(&def.place_id),
            item_counts: Some(&def.item_counts),
            meter_bases: &def.meter_bases,
        });
        let places = self.places.iter().map(|(id, def)| Values {
            entity_id: entity::Id::Place(id.clone()),
            flag_ids: &def.flag_ids,
            place_id: None,
            item_counts: Some(&def.item_counts),
            meter_bases: &def.meter_bases,
        });
        let paths = self.paths.iter().map(|def| Values {
            entity_id: entity::Id::Path(def.id.clone()),
            flag_ids: &def.flag_ids,
            place_id: None,
            item_counts: None,
            meter_bases: &def.meter_bases,
        });
        let stories = self.stories.iter().map(|(id, def)| Values {
            entity_id: entity::Id::Story(id.clone()),
            flag_ids: &def.flag_ids,
            place_id: None,
            item_counts: None,
            meter_bases: &def.meter_bases,
        });
        let world = Values {
            entity_id: entity::Id::World,
            flag_ids: &self.world.flag_ids,
            place_id: None,
            item_counts: None,
            meter_bases: &self.world.meter_bases,
        };
        (cast.chain(places).chain(paths).chain(stories)).chain([world])
    }

    /// The id of every entity the pack defines, the world's too.
    pub(crate) fn list_entity_def_ids(&self) -> BTreeSet<entity::Id> {
        let start_values = self.list_start_values();
        start_values.map(|values| values.entity_id).collect()
    }
}
