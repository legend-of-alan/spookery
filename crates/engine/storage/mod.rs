//! The journal's bundle files, the save file, the session tape, the pack lock and its guards,
//! recovery after a crash, the trim of old rounds, the pack versions the journal ran under, durable
//! writes, the writer that commits the save and journal, and the save and journal types, including
//! what a verification did not play the same way again.

pub(crate) mod bundle;
pub(crate) mod durability;
pub(crate) mod journal;
pub mod lock;
pub(crate) mod lock_guard;
pub(crate) mod pack_versions;
pub(crate) mod recovery;
pub(crate) mod retention;
pub(crate) mod save;
pub mod tape;
pub(crate) mod writer;
