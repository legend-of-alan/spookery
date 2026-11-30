//! The Spookery table engine: load a pack, run its rules, and commit or verify the journal.

pub mod check;
pub mod diagnostic;
pub mod ecs;
pub(crate) mod game;
pub(crate) mod hash;
pub mod intent;
pub mod loader;
pub(crate) mod pack_defs;
pub(crate) mod replay;
pub mod round;
pub(crate) mod rules;
pub(crate) mod session;
pub(crate) mod store;
#[cfg(feature = "testing")]
pub mod testing;

/// Any entity's id, and queries over entities; `ecs::World::entities` reads its components.
pub mod entity {
    pub use crate::ecs::entity::{IdRef, Query, QueryData, QueryFilter, With, Without};
    pub use crate::pack_defs::entity::Id;
}

/// The report of each verb a round played: its roll or its refusal.
pub mod roll {
    pub use crate::rules::roll::Report;
}

pub use diagnostic::{Code, Diagnostic};
pub use ecs::component;
pub use ecs::component::meter::Meter;
pub use ecs::component::modifier::Modifier;
pub use ecs::component::Note;
pub use ecs::entity::globals;
pub use ecs::{Presence, Reader, Save, Writer};
pub use intent::{Intent, Source, Target};
pub use pack_defs::entity::{ActorId, PathId, PlaceId, StoryId};
pub use round::verification;
pub use rules::gate::Refusal;
pub use rules::perceive::View;
pub use rules::visibility::RecipientLine;
pub use session::{migrate_pack, Session};
pub use spookery_protocol::Reason;
pub use store::save::{emit as emit_save, parse as parse_save};
pub use store::{lock, tape, PackGuard};
