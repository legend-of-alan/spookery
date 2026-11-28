//! The stages of one round, in the order `round::stage` runs them, except `recipient_filter`. `record::take_output` runs `recipient_filter`.

pub(crate) mod advance;
pub(crate) mod apply;
pub(crate) mod end;
pub(crate) mod pick;
pub(crate) mod recipient_filter;
pub(crate) mod record;
pub(crate) mod triggers;

use crate::ecs;
use crate::round::{Ledger, Time};

/// What the stages leave for `record`: the round's working copy of the save, its time, and its ledger.
pub(crate) struct Output {
    pub(crate) world: ecs::World,
    pub(crate) clock: Time,
    pub(crate) ledger: Ledger,
}
