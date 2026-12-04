//! What a `World` needs from its live state to run a round and undo it.

use crate::game::ecs::{self, undo};

/// What a `World` needs from its live state to run a round and undo it: the entity ids and kinds, the
/// report type, the `WorldAccess` key, the progress, and the undo histories.
pub trait Rollback: Sized {
    /// The id every store keys its entities by.
    type EntityId: Ord + Clone;
    /// What a component lists to say which entities it may be on.
    type EntityKind: 'static;
    /// What the round's writes report.
    type Report: ecs::Report;
    /// Opens a `Reader`, a `Writer` or the state. Only code that can build one reaches them.
    type WorldAccess: Copy;
    /// How far the state has come: the values no store holds that `Writer::rollback`
    /// puts back.
    type Progress;
    fn read_progress(&self) -> Self::Progress;
    fn set_progress(&mut self, progress: Self::Progress);
    /// Every store, by the id the save spells it, as the histories `Writer::rollback` undoes,
    /// `Writer::accept` clears and a journal line reads its changed rows from.
    fn history_mut(
        &mut self,
    ) -> impl Iterator<Item = (&'static str, &mut dyn undo::History<Self::EntityId>)>;
}
