//! Where each actor stands in its area, and the way it faces.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::game::change;
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity;
use crate::game::pack_defs::grid::Position;
use crate::Reason;
use spookery_protocol::Rotation;

/// An actor's tile and the way it faces. The area's grid gives the tile's elevation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transform {
    pub position: Position,
    pub rotation: Rotation,
}

impl ecs::Component for Transform {
    type Value = Transform;
    const ID: &'static str = "transform";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(transforms: BTreeMap<entity::Id, Self>);
}

impl ecs::Ref<'_, '_, Transform> {
    pub fn get(&self) -> Option<Transform> {
        self.store().get(self.id).copied()
    }
}

impl ecs::Mut<'_, Transform> {
    pub fn set(&mut self, transform: Transform) -> Result<(), Reason> {
        self.check_write()?;
        let before = self.store().get(self.id).copied();
        let report = change::Report::Transform(self.build_change_key(None), before);
        let (id, (store, transaction)) = (self.id.clone(), self.store_mut());
        store.set(transaction, id, Some(transform), [report]);
        Ok(())
    }
}
