//! What a round writes down.

use crate::game::change::Change;
use crate::game::pack_defs::entity::ActorId;
use crate::rules::effect::Effect;
use crate::rules::gate;
use crate::rules::roll;
use crate::storage::journal::line::Step;
use spookery_protocol::Roll;

/// Everything a round writes down, in the order it happened. `record` consumes it.
#[derive(Default)]
pub(crate) struct Ledger {
    pub refusals: Vec<gate::Refusal>,
    pub effects: Vec<Effect>,
    pub dice: Vec<String>,
    pub extra_steps: Vec<Step>,
    pub reports: Vec<roll::Report>,
    /// Every change record of the round, trigger pass by trigger pass.
    pub changes: Vec<Change>,
}

impl Ledger {
    /// Tell the actor the roll their rule made, if it made one.
    pub(crate) fn report_roll(&mut self, rolled: Option<Roll>, actor_id: Option<&ActorId>) {
        self.reports.extend(
            rolled
                .zip(actor_id)
                .map(|(roll, actor_id)| roll::Report::Rolled {
                    actor_id: actor_id.clone(),
                    roll,
                }),
        );
    }
}
