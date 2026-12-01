//! The components, one module each, and what their views share.

pub(in crate::game) mod act;
pub(in crate::game) mod actor_location;
pub(in crate::game) mod control_type;
pub(in crate::game) mod flag;
pub(in crate::game) mod item;
pub(crate) mod meter;
pub(crate) mod modifier;
pub(in crate::game) mod note;
pub(in crate::game) mod place;
pub(in crate::game) mod visit;
pub(in crate::game) mod wielded_item;

pub(crate) use act::WindowCount;
pub use act::{Act, PendingAction};
pub use actor_location::ActorLocation;
pub use control_type::ControlType;
pub use flag::Flag;
pub use item::Item;
pub use meter::Meter;
pub use modifier::Modifier;
pub use note::Note;
pub use place::Place;
pub use visit::Visit;
pub use wielded_item::WieldedItem;

use crate::ecs;
use crate::game::change::{self, Change, ChangeValue};
use crate::game::entity;
use crate::game::prelude::*;
use crate::game::{Save, WORLD_ACCESS};
use crate::Reason;

/// The component's store: only the component views under `component` reach it.
impl<'w, E: entity::Entities + ecs::Has<C>, C: ecs::Component> ecs::Ref<'w, E, C> {
    fn store(&self) -> &'w E::Store {
        self.entities.open(WORLD_ACCESS).store()
    }
}

impl<E: entity::Entities, C: ecs::Component> ecs::Mut<'_, E, C> {
    /// The key a write of the entity's `entry_id` reports: `None` when it holds one value of `C`.
    fn build_change_key(&self, entry_id: Option<&str>) -> change::Key {
        change::Key::new(C::ID, self.id.as_id_ref(), entry_id)
    }

    /// `UNKNOWN_ID` unless the collection allows a write on the entity.
    fn check_write(&self) -> Result<(), Reason> {
        let allowed = self
            .writer
            .reader()
            .open(WORLD_ACCESS)
            .allows_write(self.id);
        allowed.then_some(()).ok_or(Reason::UnknownId)
    }
}

/// The component's store, and the round's transaction its writes go through: only the
/// component views under `component` reach them.
impl<E: entity::Entities + ecs::Has<C>, C: ecs::Component> ecs::Mut<'_, E, C> {
    fn store(&self) -> &E::Store {
        self.writer.reader().open(WORLD_ACCESS).store()
    }

    fn store_mut(&mut self) -> (&mut E::Store, &mut ecs::Transaction<Save>) {
        let (entities, transaction) = self.writer.open_mut(WORLD_ACCESS);
        (entities.store_mut(), transaction)
    }
}

/// A component that is there or not, such as a flag: every one is set the same way.
impl<E, C> ecs::Mut<'_, E, C>
where
    E: entity::Entities + ecs::Has<C, Store = ecs::MapStore<E, C>>,
    C: ecs::Component<Value = ()>,
{
    /// Put `entry_id` on or take it off: set a flag or clear it.
    pub fn set(&mut self, entry_id: &str, on: bool) -> Result<(), Reason> {
        self.check_write()?;
        let (before, after) = (Some(ChangeValue::Bool(!on)), Some(ChangeValue::Bool(on)));
        let change = Change::new(self.build_change_key(Some(entry_id)), before, after);
        let entry = (self.id.clone(), entry_id.to_string());
        let (store, transaction) = self.store_mut();
        Ok(store.set(transaction, entry, on.then_some(()), [change.into()])?)
    }
}

/// A component's text as a change value, `None` when there is none.
fn build_text_value(value: Option<impl AsRef<str>>) -> Option<ChangeValue> {
    value.map(|value| ChangeValue::Text(value.as_ref().to_string()))
}
