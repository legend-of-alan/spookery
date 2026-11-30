//! The paths' components, keyed by path id. The pack's paths all exist; the save holds only
//! the flags set on them, the one a door is: `open`.

use serde::{Deserialize, Serialize};

use crate::ecs::{self, nested_map, undo};
use crate::game::component::{self, Meter};
use crate::game::{entity, Save};
use crate::pack_defs::entity::PathId;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paths {
    #[serde(with = "nested_map::lists")]
    flags: undo::Store<ecs::Map<PathId, component::Flag>>,
    /// No pack declares a path meter yet, so this stays empty and out of the save.
    #[serde(skip)]
    meters: undo::Store<ecs::Map<PathId, Meter>>,
}

impl ecs::Collection for Paths {
    type Id = PathId;
    type Parent = Save;
}

entity::has!(Paths, component::Flag, flags);
entity::has!(Paths, Meter, meters);

impl Paths {
    /// Every store, as the history a rollback undoes and an accept clears.
    pub(in crate::game) fn history_mut(&mut self) -> [&mut dyn undo::History; 2] {
        let Paths { flags, meters } = self;
        [flags, meters]
    }
}
