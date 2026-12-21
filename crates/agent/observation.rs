//! The observation each turn opens with: the game state the model reads first, mapped from
//! the host's payloads into the fields the GM uses.

use serde::{Serialize, Serializer};

use crate::protocol::{
    self, ActorSummary, Audience, CommitPayload, MenuRow, RefusedVerb, Roll, ShowEffect, Speaker,
    Speech,
};

/// The starts of the changed keys that only count acts, which a commit result leaves out.
const ACT_COUNT_KEY_PREFIXES: [&str; 3] = [
    "actor_last_act_round ",
    "actor_idle_acts_this_window ",
    "actor_live_acts_this_window ",
];

/// What the GM can see of the game when a turn starts, sent as the turn's first message on
/// every model call: the menu, the recent tape, the new player lines, the queued verbs, the
/// recent commits, what started the turn, every actor and where it is, the PCs the round
/// waits for, whether older missed messages were dropped and the world time. Sent from the
/// agent to the model.
#[derive(Serialize)]
pub(crate) struct Observation<'c> {
    pub(crate) menu: &'c [MenuRow],
    pub(crate) tape_lines: &'c [TapeLine],
    pub(crate) new_player_lines: &'c [TapeLine],
    pub(crate) queued_verbs: &'c [QueuedVerb],
    #[serde(skip_serializing_if = "<[Commit]>::is_empty")]
    pub(crate) recent_commits: &'c [Commit],
    pub(crate) cause: &'c TurnCause,
    pub(crate) actors: &'c [ActorSummary],
    pub(crate) waiting_on: &'c [String],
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
/// `new_player_lines`, a queued verb, or a commit the agent made without `end_turn` that moved
/// the world time, which the observation shows in `recent_commits`.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TurnCause {
    Speech,
    QueuedVerb,
    Commit,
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

    /// The text a rule showed, carried by the `committed` reply with `seq`.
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

/// A commit as the model reads it in the `end_turn` result and the observation's
/// `recent_commits`: the changed keys that are not act counts, the rolls and their dice, the
/// text rules showed players, and the refused verbs. `recent_commits` leaves `show_effects`
/// empty, since `tape_lines` already holds them.
#[derive(Serialize)]
pub(crate) struct Commit {
    changed_keys: Vec<String>,
    rolls: Vec<Roll>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dice: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    show_effects: Vec<ShowEffect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    refused: Vec<RefusedVerb>,
}

impl Commit {
    /// `commit` as `recent_commits` shows it, without the text its rules showed.
    pub(crate) fn from_recent_commit(commit: CommitPayload) -> Self {
        Self {
            show_effects: Vec::new(),
            ..Self::from(commit)
        }
    }
}

impl From<CommitPayload> for Commit {
    fn from(commit: CommitPayload) -> Self {
        let is_act_count =
            |key: &String| (ACT_COUNT_KEY_PREFIXES.iter()).any(|prefix| key.starts_with(prefix));
        Self {
            changed_keys: commit
                .changed_keys
                .into_iter()
                .filter(|key| !is_act_count(key))
                .collect(),
            rolls: commit.rolls,
            dice: commit.dice,
            show_effects: commit.show_effects,
            refused: commit.refused,
        }
    }
}
