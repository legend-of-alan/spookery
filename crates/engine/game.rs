//! The game: the instance an open pack plays, the save its ECS world holds, the only access to that
//! world's components, and who is seated.

pub(crate) mod change;
pub(crate) mod entity;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ecs::{self, undo, Component as _, EntityRemoval as _, Rollback as _};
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
    #[serde(default, with = "entity::rows::ids")]
    entity_ids: undo::Store<BTreeSet<entity::Id>>,
    #[serde(default, with = "entity::rows::values")]
    control_types: undo::Store<BTreeMap<entity::Id, component::ControlType>>,
    #[serde(default, with = "entity::rows::values")]
    positions: undo::Store<BTreeMap<entity::Id, component::Position>>,
    #[serde(default, with = "entity::rows::values")]
    wielded_item_ids: undo::Store<BTreeMap<entity::Id, String>>,
    #[serde(default, with = "entity::rows")]
    visits: undo::Store<ecs::Map<entity::Id, component::Visit>>,
    #[serde(default, with = "entity::rows::values")]
    acts: undo::Store<BTreeMap<entity::Id, component::Act>>,
    #[serde(default, with = "entity::rows")]
    items: undo::Store<ecs::Map<entity::Id, component::Item>>,
    #[serde(default, with = "entity::rows")]
    meters: undo::Store<ecs::Map<entity::Id, component::Meter>>,
    #[serde(default, with = "entity::rows")]
    modifiers: undo::Store<ecs::Map<entity::Id, component::Modifier>>,
    #[serde(default, with = "entity::rows::lists")]
    flags: undo::Store<ecs::Map<entity::Id, component::Flag>>,
    #[serde(default, with = "entity::rows")]
    notes: undo::Store<ecs::Map<entity::Id, component::Note>>,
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
            positions: _,
            wielded_item_ids: _,
            visits: _,
            acts: _,
            items: _,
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

/// Save rows as a journal line records them. A key is a store and an entity's row key, as
/// `meters.briar`, or a key the save writes whole, as `round_index` or `entity_ids`. A value is
/// what the save holds there, `null` when it was taken off.
pub(crate) type Rows = BTreeMap<String, serde_json::Value>;

/// The key of a row a round changed: the store's id, as the save spells it, and the entity.
pub(crate) type RowKey = (&'static str, entity::Id);

impl Save {
    /// `self`'s value of each of `changed_row_keys`, and of each key it writes whole that is not a store,
    /// such as `round_index`, where it differs from `header`. The second value is the save's own
    /// header, for the next line to compare with.
    pub(crate) fn read_rows(
        &self,
        changed_row_keys: &BTreeSet<RowKey>,
        header: &Rows,
    ) -> Result<(Rows, Rows), Reason> {
        let save = to_json_map(self)?;
        let mut rows = Rows::new();
        for (store_id, entity_id) in changed_row_keys {
            match save.get(*store_id) {
                Some(serde_json::Value::Object(store)) => {
                    let row_key = entity_id.to_string();
                    let value = store.get(&row_key).cloned();
                    rows.insert(format!("{store_id}.{row_key}"), value.unwrap_or_default());
                }
                value => {
                    rows.insert(store_id.to_string(), value.cloned().unwrap_or_default());
                }
            }
        }
        let header_now: Rows = (save.into_iter())
            .filter(|(_, value)| !value.is_object() && !value.is_array())
            .collect();
        rows.extend(diff_entries(header, &header_now));
        Ok((rows, header_now))
    }

    /// The rows that take `self` to `to`: each store row and each other key whose value differs.
    pub(crate) fn diff_rows(&self, to: &Save) -> Result<Rows, Reason> {
        let (from, to) = (to_json_map(self)?, to_json_map(to)?);
        let mut rows = diff_entries(
            &from
                .iter()
                .filter(|(_, value)| !value.is_object())
                .collect(),
            &to.iter().filter(|(_, value)| !value.is_object()).collect(),
        );
        let (from_stores, to_stores) = (list_stores(&from), list_stores(&to));
        let empty = serde_json::Map::new();
        for store_id in from_stores.keys().chain(to_stores.keys()) {
            let from_rows = from_stores.get(store_id).copied().unwrap_or(&empty);
            let to_rows = to_stores.get(store_id).copied().unwrap_or(&empty);
            let changed = diff_entries(&from_rows.iter().collect(), &to_rows.iter().collect());
            rows.extend(
                (changed.into_iter()).map(|(key, value)| (format!("{store_id}.{key}"), value)),
            );
        }
        Ok(rows)
    }

    /// `self` with `rows` put in: a store row set in its store, or taken off with `null`, and any
    /// other key set or taken off whole. A key the save does not have is `SCHEMA`.
    pub(crate) fn apply_rows(self, rows: &Rows) -> Result<Save, Reason> {
        let mut save = to_json_map(&self)?;
        for (key, value) in rows {
            let (map, row_key) = match key.split_once('.') {
                Some((store_id, row_key)) => match save.get_mut(store_id) {
                    Some(serde_json::Value::Object(store)) => (store, row_key),
                    _ => return Err(Reason::Schema),
                },
                None => (&mut save, key.as_str()),
            };
            if value.is_null() {
                map.remove(row_key);
            } else {
                map.insert(row_key.to_string(), value.clone());
            }
        }
        serde_json::from_value(serde_json::Value::Object(save)).map_err(|_| Reason::Schema)
    }
}

/// `save` as a JSON map of its top-level keys.
fn to_json_map(save: &Save) -> Result<JsonMap, Reason> {
    match serde_json::to_value(save) {
        Ok(serde_json::Value::Object(map)) => Ok(map),
        _ => Err(Reason::Schema),
    }
}

type JsonMap = serde_json::Map<String, serde_json::Value>;

/// Each store of `save`, by its id.
fn list_stores(save: &JsonMap) -> BTreeMap<&String, &JsonMap> {
    let stores = save
        .iter()
        .filter_map(|(key, value)| Some((key, value.as_object()?)));
    stores.collect()
}

/// Each key of `from` or `to` whose value differs, with its value in `to`, `null` when `to` has
/// none.
fn diff_entries<K: ToString + Ord, V: std::borrow::Borrow<serde_json::Value>>(
    from: &BTreeMap<K, V>,
    to: &BTreeMap<K, V>,
) -> Rows {
    let keys = from.keys().chain(to.keys()).collect::<BTreeSet<_>>();
    let get = |map: &BTreeMap<K, V>, key: &K| map.get(key).map(|value| value.borrow().clone());
    keys.into_iter()
        .filter(|key| get(from, key) != get(to, key))
        .map(|key| (key.to_string(), get(to, key).unwrap_or_default()))
        .collect()
}

/// How far the save has come: its round, its time and its revision, as a savepoint keeps them.
pub struct Progress {
    round_index: u64,
    world_time: u64,
    state_rev: u64,
    last_round_at: String,
}

impl ecs::Rollback for Save {
    type EntityId = entity::Id;
    type EntityKind = entity::Kind;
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
    ) -> impl Iterator<Item = (&'static str, &mut dyn undo::History<entity::Id>)> {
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
            positions,
            wielded_item_ids,
            visits,
            acts,
            items,
            meters,
            modifiers,
            flags,
            notes,
        } = self;
        let histories: [(&'static str, &mut dyn undo::History<entity::Id>); 11] = [
            ("entity_ids", entity_ids),
            (component::ControlType::STORE_ID, control_types),
            (component::Position::STORE_ID, positions),
            (component::WieldedItem::STORE_ID, wielded_item_ids),
            (component::Visit::STORE_ID, visits),
            (component::Act::STORE_ID, acts),
            (component::Item::STORE_ID, items),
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

    /// The actors at `position_text`, a place id or `path:<id>` for those walking that path, in
    /// id order.
    pub(crate) fn list_actor_ids_at(&self, position_text: &str) -> Vec<ActorId> {
        let mut actor_ids = Vec::new();
        for (entity_id, position) in self.reader().query::<&component::Position>().iter() {
            let is_here = position
                .get()
                .is_some_and(|position| position.is_at(position_text));
            if let (entity::Id::Actor(actor_id), true) = (entity_id, is_here) {
                actor_ids.push(actor_id.clone());
            }
        }
        actor_ids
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
            let entity_ids = history.list_changed_entity_ids().into_iter();
            changed.extend(entity_ids.map(|entity_id| (store_id, entity_id)));
        }
        changed
    }

    /// Make `entity_id` exist, with no component on it. It reports nothing.
    pub fn spawn_empty(&mut self, entity_id: &entity::Id) -> Result<(), Reason> {
        let (save, transaction) = self.split_mut(WORLD_ACCESS);
        Ok((save.entity_ids).set(transaction, entity_id.clone(), Some(()), [])?)
    }

    /// Take `entity_id` out, with every component on it. It reports nothing.
    pub fn despawn(&mut self, entity_id: &entity::Id) -> Result<(), Reason> {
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
            positions,
            wielded_item_ids,
            visits,
            acts,
            items,
            meters,
            modifiers,
            flags,
            notes,
        } = save;
        control_types.remove_entity(transaction, entity_id)?;
        positions.remove_entity(transaction, entity_id)?;
        wielded_item_ids.remove_entity(transaction, entity_id)?;
        visits.remove_entity(transaction, entity_id)?;
        acts.remove_entity(transaction, entity_id)?;
        items.remove_entity(transaction, entity_id)?;
        meters.remove_entity(transaction, entity_id)?;
        modifiers.remove_entity(transaction, entity_id)?;
        flags.remove_entity(transaction, entity_id)?;
        notes.remove_entity(transaction, entity_id)?;
        Ok(entity_ids.set(transaction, entity_id.clone(), None, [])?)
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

    /// Set the round the world is on, and when it was played.
    pub(crate) fn set_round(&mut self, round_index: u64, last_round_at: &str) {
        let (save, _) = self.split_mut(WORLD_ACCESS);
        save.round_index = round_index;
        save.last_round_at = last_round_at.to_string();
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
    fn a_rollback_undoes_a_spawn_and_puts_a_despawned_actor_back_on_every_store() {
        let (defs, save) = testing::load_docks();
        let world = &mut ecs::World::new(save);
        let world = &mut world.writer();
        world.open_round(defs.budget.max_state_keys_mutated);
        let before = serde_json::to_string::<Save>(world).unwrap();
        let savepoint = world.build_savepoint();
        let nell = entity::Id::Actor("nell".into());
        world.spawn_empty(&nell).expect("Nell is spawned");
        let rowan = entity::Id::Actor("rowan".into());
        world.despawn(&rowan).expect("Rowan is despawned");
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
