//! The Spookery table engine: load a pack, run its rules, and commit or verify the journal.

pub mod check;
pub mod diagnostic;
pub mod ecs;
pub(crate) mod game;
pub(crate) mod hash;
pub mod intent;
pub mod loader;
pub(crate) mod migrate;
pub(crate) mod pack_defs;
pub(crate) mod replay;
pub mod round;
pub(crate) mod rules;
pub(crate) mod session;
pub mod startup;
pub(crate) mod store;
#[cfg(feature = "testing")]
pub mod testing;
pub mod verifier;

/// Any entity's id, and queries over entities.
pub mod entity {
    pub use crate::ecs::{Query, QueryData, QueryFilter, With, Without};
    pub use crate::pack_defs::entity::{Id, Kind};
}

/// The report of each verb a round played: its roll or its refusal.
pub mod roll {
    pub use crate::rules::roll::Report;
}

pub use diagnostic::{Code, Diagnostic};
pub use game::component;
pub use game::component::meter::Meter;
pub use game::component::modifier::Modifier;
pub use game::component::Note;
pub use game::{Presence, Save};
pub use intent::{Intent, Source, Target};
pub use migrate::{pack as migrate_pack, Report as MigrateReport};
pub use pack_defs::entity::{ActorId, PathId, PlaceId, StoryId};
pub use replay::{peek, peek_digest, verification};
pub use rules::gate::Refusal;
pub use rules::perceive::View;
pub use rules::visibility::RecipientLine;
pub use session::Session;
pub use spookery_protocol::Reason;
pub use store::journal::divergence::Divergence;
pub use store::lock_guard::PackGuard;
pub use store::save::{emit as emit_save, parse as parse_save};
pub use store::{lock, tape};
