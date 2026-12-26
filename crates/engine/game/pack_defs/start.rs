//! What each entity starts with: the start values that spawn copies into the save.

use std::collections::{BTreeMap, BTreeSet};

use super::entity::{self, AreaId};
use super::{area, cast, path, story, world, PackDefs};

/// The start values kinds share. A cast member's `control_type` and the world's notes are on
/// their own defs.
pub(crate) struct Values<'d> {
    pub(crate) entity_id: entity::Id,
    /// `None` on a kind that has no area.
    pub(crate) area_id: Option<&'d AreaId>,
    pub(crate) flag_ids: &'d [String],
    /// `None` on a kind that carries no items.
    pub(crate) item_counts: Option<&'d BTreeMap<String, u32>>,
    pub(crate) meter_bases: &'d BTreeMap<String, i64>,
}

impl PackDefs {
    /// The start values of every cast member, area, path and story, and of the world.
    pub(crate) fn list_start_values(&self) -> impl Iterator<Item = Values<'_>> {
        list_values(
            &self.cast,
            &self.areas,
            &self.paths,
            &self.stories,
            &self.world,
        )
    }

    /// The id of every entity the pack defines, the world's too.
    pub(crate) fn list_entity_def_ids(&self) -> BTreeSet<entity::Id> {
        let start_values = self.list_start_values();
        start_values.map(|values| values.entity_id).collect()
    }
}

/// The start values of every cast member, area, path and story given, and of the world.
pub(crate) fn list_values<'d>(
    cast: &'d BTreeMap<entity::ActorId, cast::Def>,
    areas: &'d BTreeMap<AreaId, area::Def>,
    paths: &'d path::Paths,
    stories: &'d BTreeMap<entity::StoryId, story::Def>,
    world: &'d world::Def,
) -> impl Iterator<Item = Values<'d>> {
    let cast_values = cast.iter().map(|(id, def)| Values {
        entity_id: entity::Id::Actor(id.clone()),
        flag_ids: &def.flag_ids,
        area_id: Some(&def.area_id),
        item_counts: Some(&def.item_counts),
        meter_bases: &def.meter_bases,
    });
    let area_values = areas.iter().map(|(id, def)| Values {
        entity_id: entity::Id::Area(id.clone()),
        flag_ids: &def.flag_ids,
        area_id: None,
        item_counts: Some(&def.item_counts),
        meter_bases: &def.meter_bases,
    });
    let path_values = paths.iter().map(|def| Values {
        entity_id: entity::Id::Path(def.id.clone()),
        flag_ids: &def.flag_ids,
        area_id: None,
        item_counts: None,
        meter_bases: &def.meter_bases,
    });
    let story_values = stories.iter().map(|(id, def)| Values {
        entity_id: entity::Id::Story(id.clone()),
        flag_ids: &def.flag_ids,
        area_id: None,
        item_counts: None,
        meter_bases: &def.meter_bases,
    });
    let world_values = Values {
        entity_id: entity::Id::World,
        flag_ids: &world.flag_ids,
        area_id: None,
        item_counts: None,
        meter_bases: &world.meter_bases,
    };
    (cast_values.chain(area_values).chain(path_values))
        .chain(story_values)
        .chain([world_values])
}
