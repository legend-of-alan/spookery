//! Decide what the GM and each seated viewer may see and hear.

use crate::canon::Canon;
use crate::ecs::change::Change;
use crate::ecs::id::ActorId;
use crate::ecs::{self, Presence};
use crate::rules::effect::Effect;
use crate::rules::visibility::{self, Recipient, RecipientLine, ViewerChanges};

/// What the GM and each viewer may see and hear. Passed from the sight stage to `record`,
/// which puts it on the `round::Output`.
pub(crate) struct Sights {
    pub changed_keys: Vec<String>,
    pub lines: Vec<RecipientLine>,
    pub seen: Vec<ViewerChanges>,
}

/// Choose narrate lines and build each viewer's change summary.
/// An empty table gets only the GM summary.
pub(crate) fn run(
    canon: &Canon,
    world: &ecs::World,
    presence: &Presence,
    changes: &[Change],
    effects: &[Effect],
) -> Sights {
    let gm = visibility::show_to(canon, world, &Recipient::Gm, changes, effects);
    let mut sights = Sights {
        changed_keys: gm.changed_keys,
        lines: Vec::new(),
        seen: Vec::new(),
    };
    if presence.players == 0 {
        return sights;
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
            sights.lines.push(RecipientLine {
                to: id.clone(),
                text,
            });
        }
        if !for_actor.changed_keys.is_empty() {
            sights.seen.push(ViewerChanges {
                viewer: id,
                changed_keys: for_actor.changed_keys,
                changes: for_actor.changes,
            });
        }
    }
    sights
}
