//! The observation each turn opens with: the game state the model reads first, mapped from
//! the host's payloads into the fields the GM uses.

use serde::{Serialize, Serializer};

use crate::protocol::{
    self, ActorSummary, Audience, MenuRow, NpcDecision, PlayerVerb, RefusedVerb, Roll, RoundReport,
    ShowEffect, Speaker, Speech,
};

/// The starts of the changed keys that only count acts, which `recent_rounds` leaves out and which
/// leave a round quiet.
const ACT_COUNT_KEY_PREFIXES: [&str; 3] = [
    "actor_last_act_round ",
    "actor_idle_acts_this_window ",
    "actor_live_acts_this_window ",
];

/// Whether `key` is a changed key that only counts acts.
fn is_act_count(key: &str) -> bool {
    (ACT_COUNT_KEY_PREFIXES.iter()).any(|prefix| key.starts_with(prefix))
}

/// Whether the round that `report` tells of gave the GM nothing to narrate: it changed only act
/// counts, rolled nothing, showed no text and refused no verb. A round in which actors only wait,
/// change rotation or step within one area is quiet.
pub(crate) fn is_quiet(report: &RoundReport) -> bool {
    report.changed_keys.iter().all(|key| is_act_count(key))
        && report.rolls.is_empty()
        && report.dice.is_empty()
        && report.show_effects.is_empty()
        && report.refused.is_empty()
}

/// What the GM can see of the game when a turn starts, sent as the turn's first message on
/// every model call: the menu, the recent tape, the new player lines, the queued verbs, the
/// recent rounds, the choices NPCs' habits left open, what started the turn, every actor and where it is, whether older missed
/// messages were dropped and the world time. Sent from the agent to the model.
#[derive(Serialize)]
pub(crate) struct Observation<'c> {
    pub(crate) menu: &'c [MenuRow],
    pub(crate) tape_lines: &'c [TapeLine],
    pub(crate) new_player_lines: &'c [TapeLine],
    pub(crate) queued_verbs: &'c [QueuedVerb],
    #[serde(skip_serializing_if = "<[Round]>::is_empty")]
    pub(crate) recent_rounds: &'c [Round],
    #[serde(skip_serializing_if = "<[NpcDecision]>::is_empty")]
    pub(crate) npc_decisions: &'c [NpcDecision],
    pub(crate) cause: &'c TurnCause,
    pub(crate) actors: &'c [ActorSummary],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) is_missed_truncated: bool,
    #[serde(rename = "world_time")]
    pub(crate) world_time_ticks: u64,
}

impl Observation<'_> {
    /// The observation as the JSON the model reads.
    pub(crate) fn to_json(&self) -> String {
        serde_json::to_string(self).expect("observation json")
    }
}

/// What started a turn: a player's speech, which the observation shows in
/// `new_player_lines`, a round that ran a player's verb and did more than run habits, which the
/// observation shows in `recent_rounds`, or a choice an NPC's habits left open, which it shows in
/// `npc_decisions`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TurnCause {
    Speech,
    Round,
    NpcDecision,
}

/// One line the model reads in the observation's `tape_lines` and `new_player_lines`: a line
/// of speech, or a text a rule showed players. `seq` is the `seq` of the message that carried
/// it, which orders the tape and is left out of the JSON. The tape lines also hold text a rule
/// showed, which the session tape does not.
#[derive(Serialize)]
pub(crate) struct TapeLine {
    #[serde(skip)]
    pub(crate) seq: u64,
    from: Author,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<Audience>,
    #[serde(rename = "recipients")]
    recipient_ids: Vec<String>,
    text: String,
}

impl TapeLine {
    /// The speech a message with `seq` carried.
    pub(crate) fn from_speech(seq: u64, speech: Speech) -> Self {
        Self {
            seq,
            from: Author::Speaker(speech.from),
            to: Some(speech.to),
            recipient_ids: speech.recipient_ids,
            text: speech.text,
        }
    }

    /// The text a rule showed, carried by the `round` message with `seq`.
    pub(crate) fn from_show_effect(seq: u64, effect: ShowEffect) -> Self {
        Self {
            seq,
            from: Author::Rules,
            to: None,
            recipient_ids: effect.recipient_ids,
            text: effect.text,
        }
    }
}

/// Who a tape line is from: a speaker, written as the wire writes it, or `rules` for a text a
/// rule showed.
enum Author {
    Speaker(Speaker),
    Rules,
}

impl Serialize for Author {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Author::Speaker(speaker) => speaker.serialize(serializer),
            Author::Rules => serializer.serialize_str("rules"),
        }
    }
}

/// A queued verb as the model reads it in the observation's `queued_verbs` and in a `queue`
/// result: who does which verb, and what it is aimed at when the queue named a target.
#[derive(Serialize)]
pub(crate) struct QueuedVerb {
    #[serde(rename = "actor")]
    actor_id: String,
    #[serde(rename = "verb")]
    verb_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
}

impl QueuedVerb {
    /// The verb a `queued` message names.
    pub(crate) fn new(actor_id: String, verb_id: String, target: Option<String>) -> Self {
        Self {
            actor_id,
            verb_id,
            target,
        }
    }
}

impl From<protocol::QueuedVerb> for QueuedVerb {
    /// A verb the first `status` lists, which carries no target.
    fn from(queued: protocol::QueuedVerb) -> Self {
        Self::new(queued.actor_id, queued.verb_id, None)
    }
}

/// A round as the model reads it in the observation's `recent_rounds`: its `world_time`, whether no
/// turn has shown it yet, the players' verbs it ran, the changed keys that are not act counts, the
/// rolls and their dice, and the refused verbs. The text its rules showed is in `tape_lines`.
#[derive(Serialize)]
pub(crate) struct Round {
    #[serde(rename = "world_time")]
    world_time_ticks: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) is_new: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    player_verbs: Vec<PlayerVerb>,
    changed_keys: Vec<String>,
    rolls: Vec<Roll>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dice: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    refused: Vec<RefusedVerb>,
}

impl Round {
    /// The round at `world_time_ticks` that `report` tells of, new to the model.
    pub(crate) fn new(world_time_ticks: u64, report: RoundReport) -> Self {
        let changed_keys = report.changed_keys.into_iter();
        Self {
            world_time_ticks,
            is_new: true,
            player_verbs: report.player_verbs,
            changed_keys: changed_keys.filter(|key| !is_act_count(key)).collect(),
            rolls: report.rolls,
            dice: report.dice,
            refused: report.refused,
        }
    }

    /// Whether it ran or refused a player's verb.
    pub(crate) fn has_player_verb(&self) -> bool {
        !self.player_verbs.is_empty()
    }
}
