//! The game: the instance an open pack plays, the save its ECS world holds, the only access to that
//! world's components, and who is in the session.

pub(crate) mod change;
pub mod ecs;
pub(crate) mod entity;
pub(crate) mod pack_defs;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Reason;
use ecs::{undo, Component as _, EntityRemoval as _, Rollback as _};
use entity::component;
use pack_defs::entity::{ActorId, AreaId};
use pack_defs::PackDefs;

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

    /// The save and the defs, given back when the instance is done with them.
    pub(crate) fn into_parts(self) -> (Save, Arc<PackDefs>) {
        (self.world.into_inner(), self.defs)
    }

    /// The defs, and the world to write against them.
    pub(crate) fn split_mut(&mut self) -> (&PackDefs, ecs::Writer<'_, Save>) {
        (&self.defs, self.world.writer())
    }
}

/// The save as the file holds it: how far it has come, the ids of the entities that exist and
/// each component's store. It has no writers. `ecs::World::new` opens it to read and write.
#[derive(Default, Serialize, Deserialize)]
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
    #[serde(default, with = "entity::save_serde::ids")]
    entity_ids: undo::Store<BTreeSet<pack_defs::entity::Id>>,
    #[serde(default, with = "entity::save_serde::values")]
    control_types: undo::Store<BTreeMap<pack_defs::entity::Id, component::ControlType>>,
    #[serde(default, with = "entity::save_serde::values")]
    actor_areas: undo::Store<BTreeMap<pack_defs::entity::Id, AreaId>>,
    #[serde(default, with = "entity::save_serde::values")]
    transforms: undo::Store<BTreeMap<pack_defs::entity::Id, component::Transform>>,
    #[serde(default, with = "entity::save_serde")]
    equipment: undo::Store<ecs::Map<pack_defs::entity::Id, component::Equipment>>,
    #[serde(default, with = "entity::save_serde")]
    visits: undo::Store<ecs::Map<pack_defs::entity::Id, component::Visit>>,
    #[serde(default, with = "entity::save_serde::values")]
    acts: undo::Store<BTreeMap<pack_defs::entity::Id, component::Act>>,
    #[serde(default, with = "entity::save_serde")]
    items: undo::Store<ecs::Map<pack_defs::entity::Id, component::Item>>,
    #[serde(default, with = "entity::save_serde::floor_items")]
    floor_items: undo::Store<BTreeMap<pack_defs::entity::Id, pack_defs::grid::FloorItemCounts>>,
    #[serde(default, with = "entity::save_serde")]
    meters: undo::Store<ecs::Map<pack_defs::entity::Id, component::Meter>>,
    #[serde(default, with = "entity::save_serde")]
    modifiers: undo::Store<ecs::Map<pack_defs::entity::Id, component::Modifier>>,
    #[serde(default, with = "entity::save_serde::lists")]
    flags: undo::Store<ecs::Map<pack_defs::entity::Id, component::Flag>>,
    #[serde(default, with = "entity::save_serde")]
    notes: undo::Store<ecs::Map<pack_defs::entity::Id, component::Note>>,
}

impl Save {
    /// A save at round 0 with this one's world, seed, revisions and times, where no entity exists.
    pub(crate) fn copy_header(&self) -> Save {
        let Save {
            schema,
            world_id,
            seed,
            pack_rev,
            rules_rev,
            state_rev,
            round_index: _,
            world_time,
            last_round_at,
            entity_ids: _,
            control_types: _,
            actor_areas: _,
            transforms: _,
            equipment: _,
            visits: _,
            acts: _,
            items: _,
            floor_items: _,
            meters: _,
            modifiers: _,
            flags: _,
            notes: _,
        } = self;
        Save {
            schema: schema.clone(),
            world_id: world_id.clone(),
            seed: seed.clone(),
            pack_rev: pack_rev.clone(),
            rules_rev: *rules_rev,
            state_rev: *state_rev,
            world_time: *world_time,
            last_round_at: last_round_at.clone(),
            ..Save::default()
        }
    }
}

/// The key of a row a round changed: the store's id, as the save spells it, the entity, and the
/// entry within the entity's row when the store keeps entries by id.
pub(crate) type RowKey = (&'static str, pack_defs::entity::Id, Option<String>);

/// How far the save has come: its round, its time and its revision, as a savepoint keeps them.
pub struct Progress {
    round_index: u64,
    world_time: u64,
    state_rev: u64,
    last_round_at: String,
}

impl ecs::Rollback for Save {
    type EntityId = pack_defs::entity::Id;
    type EntityKind = pack_defs::entity::Kind;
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

    fn history_mut(
        &mut self,
    ) -> impl Iterator<Item = (&'static str, &mut dyn undo::History<pack_defs::entity::Id>)> {
        let Save {
            schema: _,
            world_id: _,
            seed: _,
            pack_rev: _,
            rules_rev: _,
            state_rev: _,
            round_index: _,
            world_time: _,
            last_round_at: _,
            entity_ids,
            control_types,
            actor_areas,
            transforms,
            equipment,
            visits,
            acts,
            items,
            floor_items,
            meters,
            modifiers,
            flags,
            notes,
        } = self;
        let histories: [(&'static str, &mut dyn undo::History<pack_defs::entity::Id>); 13] = [
            ("entity_ids", entity_ids),
            (component::ControlType::STORE_ID, control_types),
            (component::Area::STORE_ID, actor_areas),
            (component::Transform::STORE_ID, transforms),
            (component::Equipment::STORE_ID, equipment),
            (component::Visit::STORE_ID, visits),
            (component::Act::STORE_ID, acts),
            (component::Item::STORE_ID, items),
            (component::FloorItem::STORE_ID, floor_items),
            (component::Meter::STORE_ID, meters),
            (component::Modifier::STORE_ID, modifiers),
            (component::Flag::STORE_ID, flags),
            (component::Note::STORE_ID, notes),
        ];
        histories.into_iter()
    }
}

/// Opens a `Reader` or a `Writer` to an `ecs::World`, or its save. Only this file builds
/// one, and only the modules of `game` are given it.
#[derive(Clone, Copy)]
pub struct WorldAccess(());

const WORLD_ACCESS: WorldAccess = WorldAccess(());

/// Each component is read through a `Reader` and written through a `Writer`, never its whole store.
///
/// ```compile_fail
/// # use spookery_engine::{ecs, Save};
/// # fn bypass(world: &mut ecs::World<Save>, save: Save) {
/// *world.writer() = ecs::World::new(save);
/// # }
/// ```
///
/// ```compile_fail
/// # fn bypass(world: &spookery_engine::ecs::World<spookery_engine::Save>) {
/// let _ = world.control_types.len();
/// # }
/// ```
impl ecs::World<Save> {
    pub fn reader(&self) -> ecs::Reader<'_, Save> {
        ecs::Reader::new(self, WORLD_ACCESS)
    }

    pub fn writer(&mut self) -> ecs::Writer<'_, Save> {
        ecs::Writer::new(self, WORLD_ACCESS)
    }

    /// The actors in `area_id`, in id order.
    pub(crate) fn list_actor_ids_in(&self, area_id: &AreaId) -> Vec<ActorId> {
        (self.list_actor_area_ids())
            .filter(|(_, actor_area_id)| *actor_area_id == area_id)
            .map(|(actor_id, _)| actor_id.clone())
            .collect()
    }

    /// Every actor that exists and the area it is in, in id order.
    pub fn list_actor_area_ids(&self) -> impl Iterator<Item = (&ActorId, &AreaId)> {
        let areas = self.reader().query::<&component::Area>();
        (areas.iter()).filter_map(|(entity_id, area)| match entity_id {
            pack_defs::entity::Id::Actor(actor_id) => Some((actor_id, area.get()?)),
            _ => None,
        })
    }

    /// The round's memory lines, in the order they were written.
    pub(crate) fn list_memories(&self) -> impl Iterator<Item = &change::MemoryLine> {
        self.reports().iter().filter_map(|report| match report {
            change::Report::Memory(line) => Some(line),
            _ => None,
        })
    }
}

impl ecs::Writer<'_, Save> {
    /// Each row the open round changed, from every store's history. It reads the history, so call
    /// it before `accept`.
    pub(crate) fn list_changed_row_keys(&mut self) -> BTreeSet<RowKey> {
        let (save, _) = self.split_mut(WORLD_ACCESS);
        let mut changed = BTreeSet::new();
        for (store_id, history) in save.history_mut() {
            let entries = history.list_changed_entries().into_iter();
            changed.extend(entries.map(|(entity_id, entry_id)| (store_id, entity_id, entry_id)));
        }
        changed
    }

    /// Make `entity_id` exist, with no component on it. It reports nothing.
    pub fn spawn_empty(&mut self, entity_id: &pack_defs::entity::Id) {
        let (save, transaction) = self.split_mut(WORLD_ACCESS);
        (save.entity_ids).set(transaction, entity_id.clone(), Some(()), []);
    }

    /// Take `entity_id` out, with every component on it. It reports nothing.
    pub fn despawn(&mut self, entity_id: &pack_defs::entity::Id) {
        let (save, transaction) = self.split_mut(WORLD_ACCESS);
        let Save {
            schema: _,
            world_id: _,
            seed: _,
            pack_rev: _,
            rules_rev: _,
            state_rev: _,
            round_index: _,
            world_time: _,
            last_round_at: _,
            entity_ids,
            control_types,
            actor_areas,
            transforms,
            equipment,
            visits,
            acts,
            items,
            floor_items,
            meters,
            modifiers,
            flags,
            notes,
        } = save;
        control_types.remove_entity(transaction, entity_id);
        actor_areas.remove_entity(transaction, entity_id);
        transforms.remove_entity(transaction, entity_id);
        equipment.remove_entity(transaction, entity_id);
        visits.remove_entity(transaction, entity_id);
        acts.remove_entity(transaction, entity_id);
        items.remove_entity(transaction, entity_id);
        floor_items.remove_entity(transaction, entity_id);
        meters.remove_entity(transaction, entity_id);
        modifiers.remove_entity(transaction, entity_id);
        flags.remove_entity(transaction, entity_id);
        notes.remove_entity(transaction, entity_id);
        entity_ids.set(transaction, entity_id.clone(), None, []);
    }

    /// Add one to `state_rev`: `OUT_OF_RANGE` past `u64::MAX`.
    pub(crate) fn bump_state_rev(&mut self) -> Result<(), Reason> {
        self.set_state_rev(self.state_rev.checked_add(1).ok_or(Reason::OutOfRange)?);
        Ok(())
    }

    pub(crate) fn set_state_rev(&mut self, state_rev: u64) {
        let (save, _) = self.split_mut(WORLD_ACCESS);
        save.state_rev = state_rev;
    }

    pub fn set_pack_rev(&mut self, pack_rev: String) {
        let (save, _) = self.split_mut(WORLD_ACCESS);
        save.pack_rev = pack_rev;
    }

    pub fn set_world_time(&mut self, world_time: u64) {
        let (save, _) = self.split_mut(WORLD_ACCESS);
        save.world_time = world_time;
    }

    /// Set how far the world has come.
    pub(crate) fn set_progress(&mut self, progress: Progress) {
        let (save, _) = self.split_mut(WORLD_ACCESS);
        save.set_progress(progress);
    }

    /// Set the round the world is on, and when it ran.
    pub(crate) fn set_round(&mut self, round_index: u64, last_round_at: &str) {
        let (save, _) = self.split_mut(WORLD_ACCESS);
        save.round_index = round_index;
        save.last_round_at = last_round_at.to_string();
    }
}

/// Who is in the session. The host's claims own it and hand it to each round; the save never holds it.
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
    fn a_rollback_undoes_a_spawn_and_puts_a_despawned_actor_back_on_every_store() {
        let (_, save) = testing::load_docks();
        let world = &mut ecs::World::new(save);
        let world = &mut world.writer();
        world.open_round();
        let before = serde_json::to_string::<Save>(world).unwrap();
        let savepoint = world.build_savepoint();
        let nell = pack_defs::entity::Id::Actor("nell".into());
        world.spawn_empty(&nell);
        let rowan = pack_defs::entity::Id::Actor("rowan".into());
        world.despawn(&rowan);
        assert!(world.reader().contains(&nell) && !world.reader().contains(&rowan));
        let list_rowan_stores = |text: &str| -> Vec<String> {
            let save: serde_json::Value = serde_json::from_str(text).unwrap();
            let stores = save.as_object().unwrap().iter();
            let has_rowan = |(_, rows): &(&String, &serde_json::Value)| rows.get("rowan").is_some();
            stores
                .filter(has_rowan)
                .map(|(store, _)| store.clone())
                .collect()
        };
        assert!(list_rowan_stores(&before).len() > 1, "Rowan had rows");
        let despawned_text = serde_json::to_string::<Save>(world).unwrap();
        assert_eq!(list_rowan_stores(&despawned_text), Vec::<String>::new());
        world.rollback(savepoint);
        let after = serde_json::to_string::<Save>(world).unwrap();
        assert_eq!(after, before, "Nell goes and Rowan is back");
    }
}
