//! The Spookery engine: load a pack, run its rules, and commit or verify the journal.

pub mod check;
pub mod diagnostic;
pub mod fork;
pub(crate) mod game;
pub(crate) mod hash;
pub mod intent;
pub mod loader;
pub(crate) mod migrate;
pub mod round;
pub(crate) mod rules;
pub(crate) mod session;
pub mod startup;
pub(crate) mod storage;
#[cfg(feature = "testing")]
pub mod testing;
pub(crate) mod utc;
pub mod verification;

/// Any entity's id, and queries over entities.
pub mod entity {
    pub use crate::game::ecs::{Query, QueryData, QueryFilter, With, Without};
    pub use crate::game::pack_defs::entity::{Id, Kind};
}

/// The report of each verb a round played: its roll or its refusal.
pub mod roll {
    pub use crate::rules::roll::Report;
}

/// A choice an NPC's habits left open in a round.
pub mod habits {
    pub use crate::rules::habits::Decision;
}

pub use diagnostic::{Code, Diagnostic};
pub use game::ecs;
pub use game::entity::component;
pub use game::entity::component::{Meter, Modifier, Note};
pub use game::pack_defs::entity::{ActorId, AreaId, StoryId};
pub use game::pack_defs::grid::Position;
pub use game::pack_defs::item::EquipmentSlot;
pub use game::{Presence, Save};
pub use hash::compute_blake2s_hex;
pub use intent::{Intent, Source, Target};
pub use migrate::{pack as migrate_pack, Report as MigrateReport};
pub use rules::gate::Refusal;
pub use rules::view::visibility::RecipientText;
pub use rules::view::View;
pub use session::Session;
pub use spookery_protocol::Reason;
pub use startup::{peek, peek_digest};
pub use storage::journal::divergence::Divergence;
pub use storage::lock_guard::PackGuard;
pub use storage::save::{emit as emit_save, parse as parse_save};
pub use storage::{lock, tape};
