//! The components, one module each, and what their views share.

pub(in crate::game) mod act;
pub(in crate::game) mod area;
pub(in crate::game) mod control_type;
pub(in crate::game) mod equipment;
pub(in crate::game) mod flag;
pub(in crate::game) mod floor_item;
pub(in crate::game) mod item;
pub(crate) mod meter;
pub(crate) mod modifier;
pub(in crate::game) mod note;
pub(in crate::game) mod transform;
pub(in crate::game) mod visit;

pub(crate) use act::WindowCount;
pub use act::{Act, PendingAction};
pub use area::Area;
pub use control_type::ControlType;
pub use equipment::Equipment;
pub use flag::Flag;
pub use floor_item::FloorItem;
pub use item::Item;
pub use meter::Meter;
pub use modifier::Modifier;
pub use note::Note;
pub use transform::Transform;
pub use visit::Visit;

use crate::game::change;
use crate::game::ecs;
use crate::game::{Save, WORLD_ACCESS};
use crate::Reason;
use spookery_protocol::ChangeValue;

/// Says that the save keeps the component in its field `$store`, a `$type`.
macro_rules! store {
    ($store:ident: $type:ty) => {
        type State = crate::game::Save;
        type Store = crate::game::ecs::undo::Store<$type>;
        const STORE_ID: &'static str = stringify!($store);
        fn store(save: &crate::game::Save, _: crate::game::WorldAccess) -> &Self::Store {
            &save.$store
        }
        fn store_mut(
            save: &mut crate::game::Save,
            _: crate::game::WorldAccess,
        ) -> &mut Self::Store {
            &mut save.$store
        }
    };
}
use store;

impl<'w, C: ecs::Component<State = Save>> ecs::Ref<'w, '_, C> {
    fn store(&self) -> &'w C::Store {
        C::store(self.reader.state(WORLD_ACCESS), WORLD_ACCESS)
    }
}

impl<C: ecs::Component<State = Save>> ecs::Mut<'_, C> {
    /// The key a write of the entity's `entry_id` reports: `None` when it holds one value of `C`.
    fn build_change_key(&self, entry_id: Option<&str>) -> change::Key {
        change::Key::new(C::ID, self.id, entry_id)
    }

    /// `UNKNOWN_ID` unless the save has the entity and it is of a kind that may have the component.
    fn check_write(&self) -> Result<(), Reason> {
        let allowed = C::KINDS.contains(&self.id.kind()) && self.writer.reader().contains(self.id);
        allowed.then_some(()).ok_or(Reason::UnknownId)
    }

    fn store(&self) -> &C::Store {
        C::store(&self.writer, WORLD_ACCESS)
    }

    /// The component's store, and the round's transaction its writes go through.
    fn store_mut(&mut self) -> (&mut C::Store, &mut ecs::Transaction<Save>) {
        let (save, transaction) = self.writer.split_mut(WORLD_ACCESS);
        (C::store_mut(save, WORLD_ACCESS), transaction)
    }
}

/// A component's text as a change value, `None` when there is none.
fn build_text_value(value: Option<impl AsRef<str>>) -> Option<ChangeValue> {
    value.map(|value| ChangeValue::Text(value.as_ref().to_string()))
}
