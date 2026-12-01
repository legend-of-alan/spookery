//! The game: the instance an open pack plays, the save its ECS world holds, the only access to that
//! world's collections, and who is seated.

pub(crate) mod change;
pub(crate) mod entity;
pub(crate) mod prelude;

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ecs::{self, undo};
use crate::pack_defs::entity::ActorId;
use crate::pack_defs::PackDefs;
use crate::Reason;
pub use entity::component;

/// The ECS world of an open pack, which holds its save, and the pack's defs the world is read
/// against.
pub(crate) struct Instance {
    world: ecs::World<Save>,
    defs: Arc<PackDefs>,
}

impl Instance {
    /// The instance of `save`, read against `defs`.
    pub(crate) fn new(save: Save, defs: Arc<PackDefs>) -> Self {
        let world = ecs::World::new(save);
        Self { world, defs }
    }

    pub(crate) fn world(&self) -> &ecs::World<Save> {
        &self.world
    }

    pub(crate) fn defs(&self) -> &Arc<PackDefs> {
        &self.defs
    }

    /// The defs, and the world to write against them.
    pub(crate) fn split_mut(&mut self) -> (&PackDefs, &mut ecs::World<Save>) {
        (&self.defs, &mut self.world)
    }
}

/// The save as the file holds it: how far it has come and each collection's components. It has no
/// writers. `ecs::World::new` opens it to read and write.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    pub schema: String,
    #[serde(rename = "world")]
    pub world_id: String,
    /// The world's dice seed. Empty in a shipped save; chosen the first time the world opens
    /// for play.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub seed: String,
    pub pack_rev: String,
    /// Engine rules version. Missing means 0, which is not the current version.
    #[serde(default)]
    pub rules_rev: u64,
    pub state_rev: u64,
    pub round_index: u64,
    /// Ticks since the world started.
    pub world_time: u64,
    pub last_round_at: String,
    actors: entity::Actors,
    #[serde(default)]
    places: entity::Places,
    #[serde(default)]
    paths: entity::Paths,
    #[serde(default)]
    stories: entity::Stories,
    #[serde(default)]
    globals: entity::Globals,
}

/// How far the save has come: its round, its time and its revision, as a savepoint keeps them.
pub struct Progress {
    round_index: u64,
    world_time: u64,
    state_rev: u64,
    last_round_at: String,
}

impl ecs::Rollback for Save {
    type Report = change::Report;
    type WorldAccess = WorldAccess;
    type Progress = Progress;

    fn read_progress(&self) -> Progress {
        Progress {
            round_index: self.round_index,
            world_time: self.world_time,
            state_rev: self.state_rev,
            last_round_at: self.last_round_at.clone(),
        }
    }

    fn set_progress(&mut self, progress: Progress) {
        self.round_index = progress.round_index;
        self.world_time = progress.world_time;
        self.state_rev = progress.state_rev;
        self.last_round_at = progress.last_round_at;
    }

    fn history_mut(&mut self) -> impl Iterator<Item = &mut dyn undo::History> {
        (self.actors.history_mut().into_iter())
            .chain(self.places.history_mut())
            .chain(self.paths.history_mut())
            .chain(self.stories.history_mut())
            .chain(self.globals.history_mut())
    }
}

/// Opens a `Reader` or a `Writer` to an `ecs::World`, or its save to write. Only this file
/// builds one, and only the modules of `game` are given it.
pub struct WorldAccess(());

const WORLD_ACCESS: WorldAccess = WorldAccess(());

/// Each collection is read through a `Reader` and written through a `Writer`, never whole.
///
/// ```compile_fail
/// # fn bypass(world: &mut spookery_engine::ecs::World<spookery_engine::Save>) {
/// *world.actors_mut() = Default::default();
/// # }
/// ```
///
/// ```compile_fail
/// # fn bypass(world: &spookery_engine::ecs::World<spookery_engine::Save>) {
/// let _ = world.actors().control_type.len();
/// # }
/// ```
impl ecs::World<Save> {
    /// Add one to `state_rev`: `OUT_OF_RANGE` past `u64::MAX`.
    pub(crate) fn bump_state_rev(&mut self) -> Result<(), Reason> {
        self.set_state_rev(self.state_rev.checked_add(1).ok_or(Reason::OutOfRange)?);
        Ok(())
    }

    pub(crate) fn set_state_rev(&mut self, state_rev: u64) {
        let (save, _) = self.open_mut(WORLD_ACCESS);
        save.state_rev = state_rev;
    }

    pub fn set_pack_rev(&mut self, pack_rev: String) {
        let (save, _) = self.open_mut(WORLD_ACCESS);
        save.pack_rev = pack_rev;
    }

    pub fn set_world_time(&mut self, world_time: u64) {
        let (save, _) = self.open_mut(WORLD_ACCESS);
        save.world_time = world_time;
    }

    /// Set the round the world is on, and when it was played.
    pub(crate) fn set_round(&mut self, round_index: u64, last_round_at: &str) {
        let (save, _) = self.open_mut(WORLD_ACCESS);
        save.round_index = round_index;
        save.last_round_at = last_round_at.to_string();
    }

    /// The actors at `position_text`, a place id or `path:<id>` for those walking that path, in
    /// id order.
    pub(crate) fn list_actors_at(&self, position_text: &str) -> Vec<ActorId> {
        let actors = self.actors().query::<(ActorId, &component::Place)>();
        let here = (actors.iter()).filter(|(_, at)| at.is_at(position_text));
        here.map(|(id, _)| id.clone()).collect()
    }

    /// The round's memory lines, in the order they were written.
    pub(crate) fn list_memories(&self) -> impl Iterator<Item = &change::MemoryLine> {
        self.reports().iter().filter_map(|report| match report {
            change::Report::Memory(line) => Some(line),
            _ => None,
        })
    }

    pub fn actors(&self) -> ecs::Reader<'_, entity::Actors> {
        ecs::Reader::new(&self.actors, WORLD_ACCESS)
    }

    pub fn places(&self) -> ecs::Reader<'_, entity::Places> {
        ecs::Reader::new(&self.places, WORLD_ACCESS)
    }

    pub fn paths(&self) -> ecs::Reader<'_, entity::Paths> {
        ecs::Reader::new(&self.paths, WORLD_ACCESS)
    }

    pub fn stories(&self) -> ecs::Reader<'_, entity::Stories> {
        ecs::Reader::new(&self.stories, WORLD_ACCESS)
    }

    pub fn globals(&self) -> ecs::Reader<'_, entity::Globals> {
        ecs::Reader::new(&self.globals, WORLD_ACCESS)
    }

    pub fn actors_mut(&mut self) -> ecs::Writer<'_, entity::Actors> {
        let (save, transaction) = self.open_mut(WORLD_ACCESS);
        ecs::Writer::new(&mut save.actors, transaction, WORLD_ACCESS)
    }

    pub fn places_mut(&mut self) -> ecs::Writer<'_, entity::Places> {
        let (save, transaction) = self.open_mut(WORLD_ACCESS);
        ecs::Writer::new(&mut save.places, transaction, WORLD_ACCESS)
    }

    pub fn paths_mut(&mut self) -> ecs::Writer<'_, entity::Paths> {
        let (save, transaction) = self.open_mut(WORLD_ACCESS);
        ecs::Writer::new(&mut save.paths, transaction, WORLD_ACCESS)
    }

    pub fn stories_mut(&mut self) -> ecs::Writer<'_, entity::Stories> {
        let (save, transaction) = self.open_mut(WORLD_ACCESS);
        ecs::Writer::new(&mut save.stories, transaction, WORLD_ACCESS)
    }

    pub fn globals_mut(&mut self) -> ecs::Writer<'_, entity::Globals> {
        let (save, transaction) = self.open_mut(WORLD_ACCESS);
        ecs::Writer::new(&mut save.globals, transaction, WORLD_ACCESS)
    }
}

impl From<ecs::Error> for Reason {
    fn from(error: ecs::Error) -> Self {
        match error {
            ecs::Error::UnknownId => Reason::UnknownId,
            ecs::Error::Budget => Reason::Budget,
        }
    }
}

/// Who is seated. The host's seats own it and hand it to each round; the save never holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Presence {
    pub players: u32,
    pub actors_present: Vec<ActorId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn a_rollback_takes_an_added_actor_off_every_store_it_was_put_on() {
        let (defs, save) = testing::load_docks();
        let world = &mut ecs::World::new(save);
        world.open_round(defs.budget.max_state_keys_mutated);
        let before = serde_json::to_string(&**world).unwrap();
        let point = world.build_savepoint();
        let nell = ActorId::from("nell");
        world
            .actors_mut()
            .add_actor(&nell, component::ControlType::Npc, "docks_shop");
        assert!(world.actors().contains(&nell), "Nell is added");
        world.rollback(point);
        let after = serde_json::to_string(&**world).unwrap();
        assert_eq!(after, before, "her control type and place both go");
    }
}
