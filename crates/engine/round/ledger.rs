//! What a round writes down.

use crate::game::change::Change;
use crate::game::pack_defs::entity::ActorId;
use crate::intent::{Intent, Source};
use crate::rules::effect::{self, Effect};
use crate::rules::gate;
use crate::rules::roll;
use crate::storage::journal::line::Step;
use spookery_protocol::{PlayerVerb, Roll};

/// Everything a round writes down, in the order it happened. `record` consumes it.
#[derive(Default)]
pub(crate) struct Ledger {
    pub refusals: Vec<gate::Refusal>,
    pub effects: Vec<Effect>,
    pub dice: Vec<String>,
    pub extra_steps: Vec<Step>,
    pub reports: Vec<roll::Report>,
    /// The players' verbs the round ran, refused or ended, each once.
    pub player_verbs: Vec<PlayerVerb>,
    /// Every change record of the round, trigger pass by trigger pass.
    pub changes: Vec<Change>,
}

impl Ledger {
    /// Whether nothing was written down.
    pub(crate) fn is_empty(&self) -> bool {
        let Self {
            refusals,
            effects,
            dice,
            extra_steps,
            reports,
            player_verbs,
            changes,
        } = self;
        refusals.is_empty()
            && effects.is_empty()
            && dice.is_empty()
            && extra_steps.is_empty()
            && reports.is_empty()
            && player_verbs.is_empty()
            && changes.is_empty()
    }

    /// How many entries say more than that an actor acted or is held: changes that are not quiet,
    /// dice, reports and shown texts.
    pub(crate) fn count_notable_entries(&self) -> usize {
        let changes = self.changes.iter();
        let notable_changes =
            changes.filter(|change| !spookery_protocol::is_quiet_change(change.key.component_id));
        let effects = self.effects.iter();
        let shown_texts = effects.filter(|effect| matches!(effect.kind, effect::Kind::Show { .. }));
        notable_changes.count() + shown_texts.count() + self.dice.len() + self.reports.len()
    }

    /// Keep the verb of `intent` when a player queued it.
    pub(crate) fn add_player_verb(&mut self, intent: &Intent) {
        let actor_id = intent.actor_id.as_ref();
        let Some(actor_id) = actor_id.filter(|_| intent.source == Source::Player) else {
            return;
        };
        let player_verb = PlayerVerb {
            actor_id: actor_id.to_string(),
            verb_id: intent.verb_id.clone(),
        };
        if !self.player_verbs.contains(&player_verb) {
            self.player_verbs.push(player_verb);
        }
    }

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
