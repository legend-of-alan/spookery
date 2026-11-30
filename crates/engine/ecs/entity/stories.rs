//! The stories' components, keyed by story id. The pack's stories all exist; the save holds
//! only what is on them.

use serde::{Deserialize, Serialize};

use crate::ecs::component::{self, Meter};
use crate::ecs::{entity, nested_map, undo};
use crate::pack_defs::entity::StoryId;
use crate::pack_defs::PackDefs;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stories {
    /// The meters each story file declares.
    #[serde(with = "nested_map")]
    meters: undo::Store<component::Map<StoryId, Meter>>,
    #[serde(with = "nested_map::lists")]
    flags: undo::Store<component::Map<StoryId, component::Flag>>,
}

impl entity::Collection for Stories {
    type Id = StoryId;

    fn contains(&self, defs: &PackDefs, id: &StoryId) -> bool {
        defs.stories.contains_key(id)
    }

    fn list_ids<'a>(&'a self, defs: &'a PackDefs) -> entity::query::Ids<'a, Self> {
        Box::new(defs.stories.keys())
    }
}

entity::has!(Stories, Meter, meters);
entity::has!(Stories, component::Flag, flags);

impl Stories {
    /// Every store, as the history a rollback undoes and an accept clears.
    pub(in crate::ecs) fn history_mut(&mut self) -> [&mut dyn undo::History; 2] {
        let Stories { meters, flags } = self;
        [meters, flags]
    }
}
