//! Who controls each actor: a player or the engine.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity;
use crate::Reason;

/// Who controls an actor: a player, for a PC, or the engine, for an NPC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlType {
    Pc,
    Npc,
}

impl ecs::Component for ControlType {
    type Value = ControlType;
    const ID: &'static str = "control_type";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(control_types: BTreeMap<entity::Id, Self>);
}

impl From<spookery_protocol::ControlType> for ControlType {
    fn from(control_type: spookery_protocol::ControlType) -> Self {
        match control_type {
            spookery_protocol::ControlType::PcTemplate => ControlType::Pc,
            spookery_protocol::ControlType::Npc => ControlType::Npc,
        }
    }
}

impl From<ControlType> for spookery_protocol::ControlType {
    fn from(control_type: ControlType) -> Self {
        match control_type {
            ControlType::Pc => spookery_protocol::ControlType::PcTemplate,
            ControlType::Npc => spookery_protocol::ControlType::Npc,
        }
    }
}

impl ecs::Mut<'_, ControlType> {
    /// Say who controls the actor. It reports nothing.
    pub fn set(&mut self, control_type: ControlType) -> Result<(), Reason> {
        self.check_write()?;
        let (id, (store, transaction)) = (self.id.clone(), self.store_mut());
        Ok(store.set(transaction, id, Some(control_type), [])?)
    }
}

impl ecs::Ref<'_, '_, ControlType> {
    /// Who controls the actor.
    pub fn get(&self) -> Option<ControlType> {
        self.store().get(self.id).copied()
    }

    /// Whether a player controls the actor. An actor the save lacks is not a PC.
    pub fn is_pc(&self) -> bool {
        self.get() == Some(ControlType::Pc)
    }
}
