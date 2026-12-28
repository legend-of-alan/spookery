//! What each entity starts with: the start values that spawn copies into the save.

use std::collections::{BTreeMap, BTreeSet};

use super::entity::{self, AreaId};
use super::{area, cast, story, world, PackDefs};

/// The start values kinds share. A cast member's control type, area, tile and items, an area's
/// floor items and the world's notes are on their own defs.
pub(crate) struct Values<'d> {
    pub(crate) entity_id: entity::Id,
    pub(crate) flag_ids: &'d [String],
    pub(crate) meter_bases: &'d BTreeMap<String, i64>,
}

impl PackDefs {
    /// The start values of every cast member, area and story, and of the world.
    pub(crate) fn list_start_values(&self) -> impl Iterator<Item = Values<'_>> {
        list_values(&self.cast, &self.areas, &self.stories, &self.world)
    }

    /// The id of every entity the pack defines, the world's too.
    pub(crate) fn list_entity_def_ids(&self) -> BTreeSet<entity::Id> {
        let start_values = self.list_start_values();
        start_values.map(|values| values.entity_id).collect()
    }
}

/// The start values of every cast member, area and story given, and of the world.
pub(crate) fn list_values<'d>(
    cast: &'d BTreeMap<entity::ActorId, cast::Def>,
    areas: &'d BTreeMap<AreaId, area::Def>,
    stories: &'d BTreeMap<entity::StoryId, story::Def>,
    world: &'d world::Def,
) -> impl Iterator<Item = Values<'d>> {
    let cast_values = cast.iter().map(|(id, def)| Values {
        entity_id: entity::Id::Actor(id.clone()),
        flag_ids: &def.flag_ids,
        meter_bases: &def.meter_bases,
    });
    let area_values = areas.iter().map(|(id, def)| Values {
        entity_id: entity::Id::Area(id.clone()),
        flag_ids: &def.flag_ids,
        meter_bases: &def.meter_bases,
    });
    let story_values = stories.iter().map(|(id, def)| Values {
        entity_id: entity::Id::Story(id.clone()),
        flag_ids: &def.flag_ids,
        meter_bases: &def.meter_bases,
    });
    let world_values = Values {
        entity_id: entity::Id::World,
        flag_ids: &world.flag_ids,
        meter_bases: &world.meter_bases,
    };
    (cast_values.chain(area_values).chain(story_values)).chain([world_values])
}
