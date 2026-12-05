//! Decide what the GM and each viewer may see.

use crate::game::entity::component;
use crate::game::pack_defs::entity;
use crate::round;
use crate::rules::view::visibility::{self, Recipient, RecipientLine, ViewerChanges};

/// Choose narrate lines and build each viewer's change summary.
/// With no player present, only the GM gets a summary. Writes `changed_keys`, `lines` and `seen`
/// on `output`.
pub(crate) fn run(round: &round::Round<'_>, output: &mut round::Output) {
    let (defs, world) = (round.defs, &round.world);
    let (changes, effects) = (&round.ledger.changes, &round.ledger.effects);
    let gm = visibility::show_to(defs, world, &Recipient::Gm, changes, effects);
    output.changed_keys = gm.changed_keys;
    if round.presence.players == 0 {
        return;
    }
    for (entity_id, _) in world.reader().query::<&component::ControlType>().iter() {
        let entity::Id::Actor(id) = entity_id.clone() else {
            continue;
        };
        let for_actor =
            visibility::show_to(defs, world, &Recipient::Actor(id.clone()), changes, effects);
        for text in for_actor.narrations {
            output.lines.push(RecipientLine {
                actor_id: id.clone(),
                text,
            });
        }
        if !for_actor.changed_keys.is_empty() {
            output.seen.push(ViewerChanges {
                viewer_id: id,
                changed_keys: for_actor.changed_keys,
                changes: for_actor.changes,
            });
        }
    }
}
