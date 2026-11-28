//! Decide what the GM and each seated viewer may see and hear.

use crate::canon::Canon;
use crate::ecs::change::Change;
use crate::ecs::id::ActorId;
use crate::ecs::{self, Presence};
use crate::round;
use crate::rules::effect::Effect;
use crate::rules::visibility::{self, Recipient, RecipientLine, ViewerChanges};

/// Choose narrate lines and build each viewer's change summary.
/// An empty table gets only the GM summary. Writes `changed_keys`, `lines` and `seen`
/// on `output`.
pub(crate) fn run(
    canon: &Canon,
    world: &ecs::World,
    presence: &Presence,
    changes: &[Change],
    effects: &[Effect],
    output: &mut round::Output,
) {
    let gm = visibility::show_to(canon, world, &Recipient::Gm, changes, effects);
    output.changed_keys = gm.changed_keys;
    output.lines = Vec::new();
    output.seen = Vec::new();
    if presence.players == 0 {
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
