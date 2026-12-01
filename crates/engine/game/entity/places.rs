//! The places' components, keyed by place id. The pack's places all exist; the save holds
//! only what is on them.

use serde::{Deserialize, Serialize};

use crate::ecs::{self, nested_map, undo};
use crate::game::component::{self, Meter};
use crate::game::{entity, Save};
use crate::pack_defs::entity::PlaceId;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Places {
    #[serde(with = "nested_map")]
    items: undo::Store<ecs::Map<PlaceId, component::Item>>,
    /// The meters each place file declares.
    #[serde(with = "nested_map")]
    meters: undo::Store<ecs::Map<PlaceId, Meter>>,
    #[serde(with = "nested_map::lists")]
    flags: undo::Store<ecs::Map<PlaceId, component::Flag>>,
}

impl ecs::Collection for Places {
    type Id = PlaceId;
    type Parent = Save;
}

entity::has!(Places, component::Item, items);
entity::has!(Places, Meter, meters);
entity::has!(Places, component::Flag, flags);

impl Places {
    /// Every store, as the history a rollback undoes and an accept clears.
    pub(in crate::game) fn history_mut(&mut self) -> [&mut dyn undo::History; 3] {
        let Places {
            items,
            meters,
            flags,
        } = self;
        [items, meters, flags]
    }
}
