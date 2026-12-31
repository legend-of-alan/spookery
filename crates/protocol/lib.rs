//! The message envelope, player and GM payloads, and the roll band, refusal and speaker
//! they share.

mod gm;
mod message;
mod player;
mod tiles;

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A roll band on the player wire, the GM wire, and the rolls in a `RoundReport`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Success,
    Partial,
    Miss,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Partial => "partial",
            Self::Miss => "miss",
        }
    }
}

pub use gm::{
    is_act_count, parse_args, ActorSummary, AreaView, Audience, ControlType, HabitScore,
    HostStatus, MenuRow, NpcDecision, NpcDecisionReason, PackSummary, PerceiveArgs, PerceiveScope,
    PlayerVerb, QueueArgs, QueuedVerb, RefusedVerb, Roll, RoundReport, SayArgs, ShowEffect,
    StatusPresence, WorldAreaSummary, WorldView,
};
#[cfg(feature = "schema")]
pub use message::{generate_client_schema, generate_host_schema};
pub use message::{
    is_built_in, AssetBundle, ClaimArgs, ClientPayload, Command, HostPayload, Message, NoArgs,
    Role, Speech, TokenClaimArgs, VerbArgs, ASSET_BUNDLE_CAP_BYTES, COMMANDS, RECONNECT_WINDOW,
    VERSION,
};
pub use player::{
    is_named, ActorView, AreaSummary, ChangeValue, ChangeView, CommandView, ExitView, ItemStack,
    MeterView, NoteView,
};
pub use tiles::{AreaActor, CollisionLayer, GridView, Rotation, TileRectView};

/// Sent from a client to the host.
pub type ClientMessage = Message<ClientPayload>;

/// Sent from the host to a client.
pub type HostMessage = Message<HostPayload>;

/// The address the game port is bound to, which `spook run` prints on stdout as one JSON line
/// before it serves.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename = "listening")]
pub struct GameAddr {
    pub game: String,
}

/// The published client schema, `schema/client.json`. Its `$defs` hold each command's `args`.
pub const CLIENT_SCHEMA: &str = include_str!("schema/client.json");

/// Every refusal code: the `code` of a `refused` payload.
/// Strict and `Copy` on purpose: `spook verify` must fail on a code it does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Reason {
    OutOfRange,
    Budget,
    UnknownId,
    ViewerMismatch,
    Ineligible,
    ActorMismatch,
    SessionEmpty,
    PackRevMismatch,
    RulesRevMismatch,
    UnknownVerb,
    UnscopedPerceive,
    CommitConflict,
    HandEdit,
    JournalDiverged,
    StoreIo,
    Schema,
    NotInSpec,
    SessionFull,
    GmTaken,
    PcTaken,
    ChoosePc,
    MissingItem,
    LineTooLong,
    CantAfford,
    NotEquipment,
    NoExit,
    Busy,
    TriggerLeak,
    AmbiguousName,
    NotAtExit,
    NotAdjacent,
    OutOfBounds,
    Blocked,
    Occupied,
    TooSteep,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::OutOfRange => "OUT_OF_RANGE",
            Reason::Budget => "BUDGET",
            Reason::UnknownId => "UNKNOWN_ID",
            Reason::ViewerMismatch => "VIEWER_MISMATCH",
            Reason::Ineligible => "INELIGIBLE",
            Reason::ActorMismatch => "ACTOR_MISMATCH",
            Reason::SessionEmpty => "SESSION_EMPTY",
            Reason::PackRevMismatch => "PACK_REV_MISMATCH",
            Reason::RulesRevMismatch => "RULES_REV_MISMATCH",
            Reason::UnknownVerb => "UNKNOWN_VERB",
            Reason::UnscopedPerceive => "UNSCOPED_PERCEIVE",
            Reason::CommitConflict => "COMMIT_CONFLICT",
            Reason::HandEdit => "HAND_EDIT",
            Reason::JournalDiverged => "JOURNAL_DIVERGED",
            Reason::StoreIo => "STORE_IO",
            Reason::Schema => "SCHEMA",
            Reason::NotInSpec => "NOT_IN_SPEC",
            Reason::SessionFull => "SESSION_FULL",
            Reason::GmTaken => "GM_TAKEN",
            Reason::PcTaken => "PC_TAKEN",
            Reason::ChoosePc => "CHOOSE_PC",
            Reason::MissingItem => "MISSING_ITEM",
            Reason::LineTooLong => "LINE_TOO_LONG",
            Reason::CantAfford => "CANT_AFFORD",
            Reason::NotEquipment => "NOT_EQUIPMENT",
            Reason::NoExit => "NO_EXIT",
            Reason::Busy => "BUSY",
            Reason::TriggerLeak => "TRIGGER_LEAK",
            Reason::AmbiguousName => "AMBIGUOUS_NAME",
            Reason::NotAtExit => "NOT_AT_EXIT",
            Reason::NotAdjacent => "NOT_ADJACENT",
            Reason::OutOfBounds => "OUT_OF_BOUNDS",
            Reason::Blocked => "BLOCKED",
            Reason::Occupied => "OCCUPIED",
            Reason::TooSteep => "TOO_STEEP",
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Reason::RulesRevMismatch = self {
            return f.write_str("RULES_REV_MISMATCH: start a fresh save");
        }
        f.write_str(self.as_str())
    }
}

impl std::error::Error for Reason {}

/// The code as a client reads it off the wire: a `Reason` this build knows, or the
/// text of one it does not. Serializes as the bare string either way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum Code {
    Known(Reason),
    Other(String),
}

impl Code {
    /// The token as it is written on the wire.
    pub fn as_str(&self) -> &str {
        match self {
            Code::Known(reason) => reason.as_str(),
            Code::Other(code) => code,
        }
    }
}

impl From<String> for Code {
    /// A `Reason` this build knows, read through its serde token, or the text as it came.
    fn from(code: String) -> Self {
        match serde_json::from_value(serde_json::Value::String(code.clone())) {
            Ok(reason) => Code::Known(reason),
            Err(_) => Code::Other(code),
        }
    }
}

/// Sent from the host to a client as a `refused` payload.
/// Display is the sentence with the code in brackets,
/// `The session is full. [SESSION_FULL]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Refusal {
    pub code: Code,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl From<Reason> for Refusal {
    fn from(code: Reason) -> Self {
        Self {
            code: Code::Known(code),
            detail: None,
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match &self.code {
            Code::Known(reason) => *reason,
            Code::Other(code) => return write!(f, "The session refused that. [{code}]"),
        };
        let code = reason.as_str();
        let named = match &self.detail {
            Some(text) if !text.is_empty() => Some(text),
            _ => None,
        };
        let sentence = match reason {
            Reason::OutOfRange => "That is out of range.",
            Reason::Budget => "That does not fit.",
            Reason::UnknownId => "That is not in the world.",
            Reason::ViewerMismatch => "That is not your view.",
            Reason::Ineligible => "You cannot do that right now.",
            Reason::ActorMismatch => "That action is not yours.",
            Reason::SessionEmpty => "No player is in the session.",
            Reason::PackRevMismatch => "The save does not match this pack.",
            Reason::UnknownVerb => "That is not a verb.",
            Reason::UnscopedPerceive => "You cannot see that.",
            Reason::CommitConflict => "Another process holds the pack. Stop.",
            Reason::HandEdit => "The save was edited by hand.",
            Reason::JournalDiverged => "The journal does not replay.",
            Reason::StoreIo => "The session's disk refused it.",
            Reason::Schema => "That line is not valid.",
            Reason::NotInSpec => "The session does not understand that. Type help.",
            Reason::SessionFull => "The session is full.",
            Reason::GmTaken => "The GM role is already taken.",
            Reason::PcTaken => "That character is already taken.",
            Reason::MissingItem => "You do not have that.",
            Reason::NotEquipment => "You cannot equip that.",
            Reason::LineTooLong => "That line is too long.",
            Reason::ChoosePc => "Choose a character.",
            Reason::NoExit => match named {
                Some(text) => return write!(f, "{text} [{code}]"),
                None => "There is no exit that way.",
            },
            Reason::NotAtExit => match named {
                Some(tile) => return write!(f, "Stand on {tile} to go that way. [{code}]"),
                None => "You are not at that exit.",
            },
            Reason::NotAdjacent => "That is more than one step away.",
            Reason::OutOfBounds => "There is nothing there to stand on.",
            Reason::Blocked => "Something is in the way.",
            Reason::Occupied => "Someone is standing there.",
            Reason::TooSteep => "That is too high to climb.",
            Reason::Busy => "You are busy.",
            Reason::AmbiguousName => match named {
                Some(name) => {
                    return write!(f, "More than one thing here is called {name}. [{code}]")
                }
                None => "More than one thing here has that name.",
            },
            Reason::CantAfford => match named {
                Some(what) => return write!(f, "You cannot afford {what}. [{code}]"),
                None => "You cannot afford that.",
            },
            Reason::RulesRevMismatch | Reason::TriggerLeak => "The session refused that.",
        };
        write!(f, "{sentence} [{code}]")
    }
}

/// Who spoke: the `from` of a speech on the wire and the tape. Written `gm`, `player:<id>` or
/// `npc:<id>`; `FromStr` refuses an empty or whitespace id and any other prefix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(try_from = "String", into = "String")]
pub enum Speaker {
    Gm,
    Player(String),
    Npc(String),
}

impl fmt::Display for Speaker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Speaker::Gm => f.write_str("gm"),
            Speaker::Player(id) => write!(f, "player:{id}"),
            Speaker::Npc(id) => write!(f, "npc:{id}"),
        }
    }
}

impl FromStr for Speaker {
    type Err = Reason;

    fn from_str(text: &str) -> Result<Self, Reason> {
        if text == "gm" {
            return Ok(Speaker::Gm);
        }
        let (kind, id) = text.split_once(':').ok_or(Reason::Schema)?;
        if id.is_empty() || id.chars().any(char::is_whitespace) {
            return Err(Reason::Schema);
        }
        match kind {
            "player" => Ok(Speaker::Player(id.to_string())),
            "npc" => Ok(Speaker::Npc(id.to_string())),
            _ => Err(Reason::Schema),
        }
    }
}

impl TryFrom<String> for Speaker {
    type Error = Reason;

    fn try_from(text: String) -> Result<Self, Reason> {
        text.parse()
    }
}

impl From<Speaker> for String {
    fn from(speaker: Speaker) -> Self {
        speaker.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Reason; 35] = [
        Reason::OutOfRange,
        Reason::Budget,
        Reason::UnknownId,
        Reason::ViewerMismatch,
        Reason::Ineligible,
        Reason::ActorMismatch,
        Reason::SessionEmpty,
        Reason::PackRevMismatch,
        Reason::RulesRevMismatch,
        Reason::UnknownVerb,
        Reason::UnscopedPerceive,
        Reason::CommitConflict,
        Reason::HandEdit,
        Reason::JournalDiverged,
        Reason::StoreIo,
        Reason::TriggerLeak,
        Reason::Schema,
        Reason::NotInSpec,
        Reason::SessionFull,
        Reason::GmTaken,
        Reason::PcTaken,
        Reason::ChoosePc,
        Reason::MissingItem,
        Reason::LineTooLong,
        Reason::CantAfford,
        Reason::NotEquipment,
        Reason::NoExit,
        Reason::Busy,
        Reason::AmbiguousName,
        Reason::NotAtExit,
        Reason::NotAdjacent,
        Reason::OutOfBounds,
        Reason::Blocked,
        Reason::Occupied,
        Reason::TooSteep,
    ];

    /// A new variant fails to compile here until it is added to `ALL`.
    fn is_listed(reason: Reason) -> bool {
        match reason {
            Reason::OutOfRange
            | Reason::Budget
            | Reason::UnknownId
            | Reason::ViewerMismatch
            | Reason::Ineligible
            | Reason::ActorMismatch
            | Reason::SessionEmpty
            | Reason::PackRevMismatch
            | Reason::RulesRevMismatch
            | Reason::UnknownVerb
            | Reason::UnscopedPerceive
            | Reason::CommitConflict
            | Reason::HandEdit
            | Reason::JournalDiverged
            | Reason::StoreIo
            | Reason::TriggerLeak
            | Reason::Schema
            | Reason::NotInSpec
            | Reason::SessionFull
            | Reason::GmTaken
            | Reason::PcTaken
            | Reason::ChoosePc
            | Reason::MissingItem
            | Reason::LineTooLong
            | Reason::CantAfford
            | Reason::NotEquipment
            | Reason::NoExit
            | Reason::Busy
            | Reason::AmbiguousName
            | Reason::NotAtExit
            | Reason::NotAdjacent
            | Reason::OutOfBounds
            | Reason::Blocked
            | Reason::Occupied
            | Reason::TooSteep => ALL.contains(&reason),
        }
    }

    #[test]
    fn every_token_round_trips() {
        for reason in ALL {
            assert!(is_listed(reason));
            assert!(!reason.as_str().is_empty());
            let stored = serde_json::to_string(&reason).unwrap();
            assert_eq!(stored, format!("\"{}\"", reason.as_str()));
            assert_eq!(serde_json::from_str::<Reason>(&stored).unwrap(), reason);
            let code = serde_json::from_str::<Code>(&stored).unwrap();
            assert_eq!(code, Code::Known(reason));
        }
        assert!(serde_json::from_str::<Reason>("\"NEW_CODE\"").is_err());
    }

    #[test]
    fn a_refusal_is_a_sentence_with_the_code() {
        let line = |code: Reason| Refusal::from(code).to_string();
        assert!(line(Reason::LineTooLong) == "That line is too long. [LINE_TOO_LONG]");
        assert_eq!(
            line(Reason::RulesRevMismatch),
            "The session refused that. [RULES_REV_MISMATCH]"
        );
        let unknown = Refusal {
            code: Code::Other("NEW_CODE".into()),
            detail: None,
        };
        assert_eq!(unknown.to_string(), "The session refused that. [NEW_CODE]");
        assert_eq!(line(Reason::ChoosePc), "Choose a character. [CHOOSE_PC]");
        for raw in [
            r#"{"kind":"refused","code":"CANT_AFFORD","detail":"vigor"}"#,
            r#"{"kind":"refused","code":"SCHEMA"}"#,
            r#"{"kind":"refused","code":"NEW_CODE"}"#,
        ] {
            let payload: HostPayload = serde_json::from_str(raw).unwrap();
            assert!(matches!(payload, HostPayload::Refused(_)));
            assert_eq!(serde_json::to_string(&payload).unwrap(), raw);
        }
    }

    #[test]
    fn a_speaker_is_gm_or_a_prefixed_id() {
        for (text, speaker) in [
            ("gm", Speaker::Gm),
            ("player:rowan", Speaker::Player("rowan".into())),
            ("npc:mira", Speaker::Npc("mira".into())),
            ("player:a:b", Speaker::Player("a:b".into())),
        ] {
            assert_eq!(text.parse::<Speaker>(), Ok(speaker.clone()));
            assert_eq!(speaker.to_string(), text);
        }
        for text in [
            "",
            "somebody",
            "player:",
            "npc:",
            "player:a b",
            "pc:rowan",
            "gm ",
        ] {
            assert_eq!(text.parse::<Speaker>(), Err(Reason::Schema), "{text}");
        }
    }
}
