//! Decide what the GM and each seated viewer may see and hear.

use crate::canon::Canon;
use crate::ecs::change::Change;
use crate::ecs::id::ActorId;
use crate::ecs::{self, Presence};
use crate::rules::effect::Effect;
use crate::rules::visibility::{self, Recipient, RecipientLine, ViewerChanges};

/// What the GM and each viewer may see and hear. Passed from the show stage to `record`,
/// which puts it on the `round::Output`.
pub(crate) struct Shown {
    pub changed_keys: Vec<String>,
    pub lines: Vec<RecipientLine>,
    pub seen: Vec<ViewerChanges>,
}

/// Show narrate lines and build each viewer's change summary.
/// An empty table gets only the GM summary.
pub(crate) fn run(
    canon: &Canon,
    world: &ecs::World,
    presence: &Presence,
    changes: &[Change],
    effects: &[Effect],
) -> Shown {
    let gm = visibility::show_to(canon, world, &Recipient::Gm, changes, effects);
    let mut shown = Shown {
        changed_keys: gm.changed_keys,
        lines: Vec::new(),
        seen: Vec::new(),
    };
    if presence.players == 0 {
        return shown;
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
            shown.lines.push(RecipientLine {
                to: id.clone(),
                text,
            });
        }
        if !for_actor.changed_keys.is_empty() {
            shown.seen.push(ViewerChanges {
                viewer: id,
                changed_keys: for_actor.changed_keys,
                changes: for_actor.changes,
            });
        }
    }
    shown
}
