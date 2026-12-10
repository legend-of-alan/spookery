//! Visits: the places an actor has stood, and the paths of the exits they saw there.

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity;
use crate::Reason;

/// A visit: a place an actor has stood at the end of a round, under the place's id, with the
/// ids of the paths of the exits they saw there then.
pub struct Visit;

impl ecs::Component for Visit {
    type Value = Vec<String>;
    const ID: &'static str = "visit";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(visits: ecs::Map<entity::Id, Self>);
}

impl ecs::Mut<'_, Visit> {
    /// The actor saw the exits of paths `path_ids` at `place_id`, for `text::build_map`. No key
    /// answers for it, so nothing is reported.
    pub fn set(&mut self, place_id: &str, path_ids: Vec<String>) -> Result<(), Reason> {
        self.check_write()?;
        let entry = (self.id.clone(), place_id.to_string());
        let (store, transaction) = self.store_mut();
        store.set(transaction, entry, Some(path_ids), []);
        Ok(())
    }
}
