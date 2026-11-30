//! Decide what the GM and each viewer may see and hear.

use crate::ecs::id::ActorId;
use crate::round::{self, Round};
use crate::rules::visibility::{self, Recipient, RecipientLine, ViewerChanges};

/// Choose narrate lines and build each viewer's change summary.
/// With no player present, only the GM gets a summary. Writes `changed_keys`, `lines` and `seen`
/// on `output`.
pub(crate) fn run(round: &Round<'_>, output: &mut round::Output) {
    let (canon, world) = (round.canon, &*round.world);
    let (changes, effects) = (&round.ledger.changes, &round.ledger.effects);
    let gm = visibility::show_to(canon, world, &Recipient::Gm, changes, effects);
    output.changed_keys = gm.changed_keys;
    if round.presence.players == 0 {
        return;
    }
    for id in world.actors().query::<ActorId>().iter().cloned() {
        let for_actor = visibility::show_to(
            canon,
            world,
            &Recipient::Actor(id.clone()),
            changes,
            effects,
        );
        for text in for_actor.narrations {
            output.lines.push(RecipientLine {
                to: id.clone(),
                text,
            });
        }
        if !for_actor.changed_keys.is_empty() {
            output.seen.push(ViewerChanges {
                viewer: id,
                changed_keys: for_actor.changed_keys,
                changes: for_actor.changes,
            });
        }
    }
}
