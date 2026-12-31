//! Action state: how many times an actor has acted, and the action they are still on.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::game::change::{self, Change};
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, AreaId};
use crate::game::Save;
use crate::intent::Target;
use crate::Reason;
use spookery_protocol::ChangeValue;

/// How many times an actor has acted, and the action they are still on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Act {
    pub last_act_round: u64,
    pub idle_acts_this_window: u32,
    pub live_acts_this_window: u32,
    #[serde(
        rename = "busy_until",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub busy_until_ticks: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingAction>,
    /// The world time the GM's hold ends at, which stays here after it has passed.
    #[serde(
        rename = "held_until",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub held_until_ticks: Option<u64>,
}

/// What an actor who has not acted holds, and so what one with no save row for it reads.
static NOT_ACTED: Act = Act {
    last_act_round: 0,
    idle_acts_this_window: 0,
    live_acts_this_window: 0,
    busy_until_ticks: None,
    pending: None,
    held_until_ticks: None,
};

/// Its change keys name what moved instead: `busy`, `held_until`, `last_act_round` or an act
/// window's count, such as `actor_busy rowan`.
impl ecs::Component for Act {
    type Value = Act;
    const ID: &'static str = "act";
    const KINDS: &'static [entity::Kind] = &[entity::Kind::Actor];
    component::store!(acts: BTreeMap<entity::Id, Self>);
}

/// The component ids `Act`'s change keys spell.
impl Act {
    /// `busy_until_ticks` and `pending`.
    pub(crate) const BUSY: &'static str = "busy";
    const HELD_UNTIL: &'static str = "held_until";
    const LAST_ACT_ROUND: &'static str = "last_act_round";
    const IDLE_ACTS_THIS_WINDOW: &'static str = "idle_acts_this_window";
    const LIVE_ACTS_THIS_WINDOW: &'static str = "live_acts_this_window";
}

impl<'w> ecs::Ref<'w, '_, Act> {
    /// The actor's action state: its save row, or `NOT_ACTED` when it has none.
    pub fn get(&self) -> &'w Act {
        self.store().get(self.id).unwrap_or(&NOT_ACTED)
    }

    /// Busy means an action under way, or a cooldown whose `busy_until_ticks` is still after
    /// `world_time`. An action stays under way until the round that reaches its end tick.
    pub fn is_busy(&self, world_time: u64) -> bool {
        let act = self.get();
        act.pending.is_some()
            || act
                .busy_until_ticks
                .is_some_and(|until_ticks| until_ticks > world_time)
    }

    /// The world time the GM's hold on the actor ends at, when that is after `world_time`.
    pub fn find_hold_end(&self, world_time: u64) -> Option<u64> {
        self.get()
            .held_until_ticks
            .filter(|until_ticks| *until_ticks > world_time)
    }
}

impl ecs::Mut<'_, Act> {
    /// The one write to the actor's action state: `edit` made to what they hold, reporting the
    /// change under `component_id` as `read` reads the action state before and after. An action
    /// state back at `NOT_ACTED` leaves the save.
    fn write(
        &mut self,
        component_id: &'static str,
        read: impl Fn(&Act) -> Option<ChangeValue>,
        edit: impl FnOnce(&mut Act),
    ) -> Result<(), Reason> {
        self.check_write()?;
        let act = self.store().get(self.id).unwrap_or(&NOT_ACTED);
        let before = read(act);
        let mut next = act.clone();
        edit(&mut next);
        let key = change::Key::new(component_id, self.id, None);
        let change = Change::new(key, before, read(&next));
        let next = (next != NOT_ACTED).then_some(next);
        let (id, (acts, transaction)) = (self.id.clone(), self.store_mut());
        acts.set(transaction, id, next, [change.into()]);
        Ok(())
    }

    /// Keep the actor busy until `until_ticks`, on `pending` while an action is under way and on
    /// `None` through a cooldown.
    pub fn set_busy(
        &mut self,
        until_ticks: u64,
        pending: Option<PendingAction>,
    ) -> Result<(), Reason> {
        self.write(Act::BUSY, build_busy_value, |act| {
            (act.busy_until_ticks, act.pending) = (Some(until_ticks), pending);
        })
    }

    /// End the actor's action under way, if any, and free them. The action, so `cancel` and
    /// `end` see it.
    pub fn take_pending(&mut self) -> Result<Option<PendingAction>, Reason> {
        let mut taken = None;
        self.write(Act::BUSY, build_busy_value, |act| {
            taken = act.pending.take();
            act.busy_until_ticks = None;
        })?;
        Ok(taken)
    }

    /// Keep the engine from running the actor's habits until `until_ticks`, in place of any earlier hold.
    /// `None` releases it.
    pub(crate) fn set_held_until(&mut self, until_ticks: Option<u64>) -> Result<(), Reason> {
        let read = |act: &Act| act.held_until_ticks.map(build_count_value);
        self.write(Act::HELD_UNTIL, read, |act| {
            act.held_until_ticks = until_ticks
        })
    }

    /// Count one act for the actor in round `round_index`, in the act window the session is in:
    /// the idle one when no player is in the session. Only the keys whose values move are reported.
    pub fn count(&mut self, round_index: u64, player_count: u32) -> Result<(), Reason> {
        let read = |act: &Act| Some(build_count_value(act.last_act_round));
        self.write(Act::LAST_ACT_ROUND, read, |act| {
            act.last_act_round = round_index
        })?;
        let window_count = match player_count {
            0 => WindowCount::Idle,
            _ => WindowCount::Live,
        };
        let read = |act: &Act| Some(build_count_value(window_count.get(act).into()));
        self.write(window_count.id(), read, |act| {
            let count = window_count.get_mut(act);
            *count = count.saturating_add(1);
        })
    }
}

impl ecs::Writer<'_, Save> {
    /// Set the `window` count back to 0 on every actor.
    pub(crate) fn reset_window_count(&mut self, window: WindowCount) -> Result<(), Reason> {
        let actors = self.reader().query::<&component::ControlType>();
        let entity_ids: Vec<_> = actors.iter().map(|(id, _)| id.clone()).collect();
        for entity_id in &entity_ids {
            let read = |act: &Act| Some(build_count_value(window.get(act).into()));
            let mut action_state = self.get_mut::<Act>(entity_id);
            action_state.write(window.id(), read, |act| *window.get_mut(act) = 0)?;
        }
        Ok(())
    }
}

/// The tick the actor is busy until, as a change value.
fn build_busy_value(act: &Act) -> Option<ChangeValue> {
    act.busy_until_ticks.map(build_count_value)
}

/// A count as a change value.
fn build_count_value(count: u64) -> ChangeValue {
    ChangeValue::Number(count.try_into().unwrap_or(i64::MAX))
}

/// One of the `Act` counts the end of its act window sets back to 0.
#[derive(Clone, Copy)]
pub(crate) enum WindowCount {
    Idle,
    Live,
}

impl WindowCount {
    /// The id this count's change keys spell.
    fn id(self) -> &'static str {
        match self {
            WindowCount::Idle => Act::IDLE_ACTS_THIS_WINDOW,
            WindowCount::Live => Act::LIVE_ACTS_THIS_WINDOW,
        }
    }

    /// This count on `act`.
    pub(crate) fn get(self, act: &Act) -> u32 {
        match self {
            WindowCount::Idle => act.idle_acts_this_window,
            WindowCount::Live => act.live_acts_this_window,
        }
    }

    /// This count on `act`, to write.
    pub(crate) fn get_mut(self, act: &mut Act) -> &mut u32 {
        match self {
            WindowCount::Idle => &mut act.idle_acts_this_window,
            WindowCount::Live => &mut act.live_acts_this_window,
        }
    }
}

/// A timed action that ends when `busy_until_ticks` is reached: its verb, who queued it, the
/// target it was queued against, the area it started in, and the rule it started with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingAction {
    #[serde(rename = "verb")]
    pub verb_id: String,
    pub source: crate::intent::Source,
    #[serde(default, skip_serializing_if = "Target::is_empty")]
    pub target: Target,
    /// The area whose exits and tiles `target` names.
    #[serde(rename = "area")]
    pub area_id: AreaId,
    #[serde(rename = "rule")]
    pub rule_id: String,
}
