//! The stories' components, keyed by story id. The pack's stories all exist; the save holds
//! only what is on them.

use serde::{Deserialize, Serialize};

use crate::ecs::{self, nested_map, undo};
use crate::game::component::{self, Meter};
use crate::game::{entity, Save};
use crate::pack_defs::entity::StoryId;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stories {
    /// The meters each story file declares.
    #[serde(with = "nested_map")]
    meters: undo::Store<ecs::Map<StoryId, Meter>>,
    #[serde(with = "nested_map::lists")]
    flags: undo::Store<ecs::Map<StoryId, component::Flag>>,
}

impl ecs::Collection for Stories {
    type Id = StoryId;
    type Parent = Save;
}

entity::has!(Stories, Meter, meters);
entity::has!(Stories, component::Flag, flags);

impl Stories {
    /// Every store, as the history a rollback undoes and an accept clears.
    pub(in crate::game) fn history_mut(&mut self) -> [&mut dyn undo::History; 2] {
        let Stories { meters, flags } = self;
        [meters, flags]
    }
}
