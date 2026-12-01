//! The paths' components, keyed by path id. The pack's paths all exist; the save holds only
//! the flags set on them, the one a door is: `open`.

use serde::{Deserialize, Serialize};

use crate::ecs::component::{self, Meter};
use crate::ecs::{entity, nested_map, undo};
use crate::pack_defs::entity::PathId;
use crate::pack_defs::PackDefs;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paths {
    #[serde(with = "nested_map::lists")]
    flags: undo::Store<component::Map<PathId, component::Flag>>,
    /// No pack declares a path meter yet, so this stays empty and out of the save.
    #[serde(skip)]
    meters: undo::Store<component::Map<PathId, Meter>>,
}

impl entity::Collection for Paths {
    type Id = PathId;

    fn contains(&self, defs: &PackDefs, id: &PathId) -> bool {
        defs.paths.get(id).is_some()
    }

    fn list_ids<'a>(&'a self, defs: &'a PackDefs) -> entity::query::Ids<'a, Self> {
        Box::new(defs.paths.list_ids())
    }
}

entity::has!(Paths, component::Flag, flags);
entity::has!(Paths, Meter, meters);

impl Paths {
    /// Every store, as the history a rollback undoes and an accept clears.
    pub(in crate::ecs) fn history_mut(&mut self) -> [&mut dyn undo::History; 2] {
        let Paths { flags, meters } = self;
        [flags, meters]
    }
}
