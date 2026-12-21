//! The GM's command arguments, the payloads of its `perceive`, `status` and `committed` replies,
//! and the result `/mcp` answers a tool call with.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{HostMessage, ItemStack, MeterView, Outcome, Refusal};

/// Deserialize a tool's arguments. `None` is `{}`; the argument types decide what is required.
pub fn parse_args<T: DeserializeOwned>(
    arguments: Option<&Map<String, Value>>,
) -> Result<T, serde_json::Error> {
    serde_json::from_value(Value::Object(arguments.cloned().unwrap_or_default()))
}

/// The GM's `perceive` command arguments, sent from a GM client to the host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PerceiveArgs {
    /// What the GM reads. The schema requires it, and the host refuses a call without it as
    /// `UNSCOPED_PERCEIVE`.
    #[cfg_attr(feature = "schema", schemars(required))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<PerceiveScope>,
}

/// What a `perceive` reads: the whole world, one place, or what one actor sees. On the wire it
/// is `"world"`, `{"place": "<id>"}` or `{"actor": "<id>"}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(inline))]
#[serde(rename_all = "lowercase")]
pub enum PerceiveScope {
    World,
    Place(String),
    Actor(String),
}

/// The payload of the reply to a `perceive` of one place, sent from the host to a GM client: the
/// place as it is, whatever the actors there can see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PlaceView {
    #[serde(rename = "place")]
    pub place_id: String,
    pub name: String,
    /// The prose of the place, from its place page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Every exit that exists, even one not yet revealed to any actor.
    pub exits: Vec<ExitSummary>,
    /// The actors in the place, in id order.
    #[serde(rename = "actors")]
    pub actor_ids: Vec<String>,
    /// The name of each of `actors`, in the same order.
    pub actor_names: Vec<String>,
    /// The items lying in the place.
    pub items: Vec<ItemStack>,
    /// The place's own meters, without hidden ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meters: Vec<MeterView>,
    /// The staging only the GM reads, `gm_notes` in the place's file, cut at 800 characters.
    /// Left out when the place has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gm_notes: Option<String>,
}

/// The payload of the reply to a `perceive` of the whole world, sent from the host to a GM
/// client: the world's meters, without hidden ones, and every place that exists, in id order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WorldView {
    pub world_meters: Vec<MeterView>,
    pub places: Vec<WorldPlaceSummary>,
}

/// A place and every exit that exists there, in `WorldView`, sent from the host to a GM
/// client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WorldPlaceSummary {
    pub id: String,
    pub name: String,
    pub exits: Vec<ExitSummary>,
}

/// An exit without its ticks, which are read for the actor who walks it, in `PlaceView` and
/// `WorldPlaceSummary`, sent from the host to a GM client. Its fields mean what they do in an
/// `ExitView`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExitSummary {
    #[serde(rename = "path")]
    pub path_id: String,
    pub name: String,
    #[serde(rename = "place")]
    pub place_id: String,
    pub place_name: String,
    pub locked: bool,
}

/// The GM's `commit` command arguments, sent from a GM client to the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CommitArgs {
    pub include_round: bool,
    #[serde(rename = "session", default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// Who hears a say: everyone in the session, everyone in one place, or one actor. On the wire
/// it is `"session"`, `{"place": "<id>"}` or `{"actor": "<id>"}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(inline))]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    Session,
    Place(String),
    Actor(String),
}

/// The `say` command arguments of a player or the GM, sent from a client to the host. Only
/// the GM may set `as`, the bare id of an NPC to speak as, and may then leave out `to`: the
/// NPC's place hears it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SayArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Audience>,
    pub text: String,
    #[serde(rename = "as", default, skip_serializing_if = "Option::is_none")]
    pub npc_id: Option<String>,
}

/// The GM's `queue` command arguments, sent from a GM client to the host.
/// Serialized, a call names only the fields that are set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct QueueArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_index: Option<u64>,
    /// The actor the verb is for. The schema requires it, and the host refuses a call without
    /// it as `SCHEMA`.
    #[cfg_attr(feature = "schema", schemars(required))]
    #[serde(rename = "actor", skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    /// The verb to queue. The schema requires it, and the host refuses a call without it as
    /// `SCHEMA`.
    #[cfg_attr(feature = "schema", schemars(required))]
    #[serde(rename = "verb", skip_serializing_if = "Option::is_none")]
    pub verb_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(rename = "to", default, skip_serializing_if = "Option::is_none")]
    pub message_to: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rationale_code: String,
}

/// The payload of the GM's `status` reply, sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HostStatus {
    pub presence: StatusPresence,
    pub world_time: u64,
    pub round_index: u64,
    pub state_rev: u64,
    pub pack_rev: String,
    pub last_round_at: String,
    pub queued: Vec<QueuedVerb>,
    /// Every actor that exists, PCs and NPCs, in id order.
    pub actors: Vec<ActorSummary>,
    /// The actor ids the round waits for, in `actors_present` order: each claimed PC that is not
    /// busy and has no verb queued.
    pub waiting_on: Vec<String>,
    /// Only in the first `status` a GM connection gets, the reply to a GM `claim` by token
    /// included. Every later one leaves it out, so a client keeps it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<PackSummary>,
    /// Older missed messages were dropped past the host's cap, in the `status` reply to a GM
    /// `claim` by token. Left out when none were.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_missed_truncated: bool,
}

/// Part of `HostStatus`, sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StatusPresence {
    pub players: u32,
    pub actors_present: Vec<String>,
}

/// An actor and where it is, in `HostStatus`, sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ActorSummary {
    pub id: String,
    /// The id of the place the actor is in, or `path:<id>` while it walks that path.
    #[serde(rename = "place")]
    pub place_id: String,
}

/// A queued verb in `HostStatus`, sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct QueuedVerb {
    pub id: String,
    #[serde(rename = "actor")]
    pub actor_id: String,
    #[serde(rename = "verb")]
    pub verb_id: String,
}

/// One text a rule's `show` effect sent to claimed players in a round, with every claimed player
/// who got it as a `text` message. The client decides how to present it. Part of
/// `CommitPayload`, sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ShowEffect {
    pub text: String,
    #[serde(rename = "recipients")]
    pub recipient_ids: Vec<String>,
}

/// One queued verb a commit's rounds refused. Part of `CommitPayload`, sent from the host to
/// a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RefusedVerb {
    #[serde(rename = "actor")]
    pub actor_id: String,
    #[serde(rename = "verb")]
    pub verb_id: String,
    #[serde(flatten)]
    pub refusal: Refusal,
}

/// The payload of the GM's `committed` reply, sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CommitPayload {
    pub state_rev: u64,
    pub changed_keys: Vec<String>,
    pub journal_path: Option<String>,
    pub rolls: Vec<Roll>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dice: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub show_effects: Vec<ShowEffect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<RefusedVerb>,
}

/// One roll in `CommitPayload`, sent from the host to a GM client. Its dice are in the
/// payload's `dice` lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Roll {
    pub total: i64,
    pub success_at: i64,
    pub outcome: Outcome,
}

/// Whether a cast entry is an NPC or a PC, sent from the host to a GM client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ControlType {
    Npc,
    Pc,
}

/// One verb or habit in a `PackSummary`'s `menu`, sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MenuRow {
    pub id: String,
    pub kind: String,
    pub target: String,
}

/// Part of `HostStatus`, sent from the host to a GM client.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PackSummary {
    pub menu: Vec<MenuRow>,
    pub control_types: std::collections::BTreeMap<String, ControlType>,
    pub places: std::collections::BTreeMap<String, String>,
    pub cast: std::collections::BTreeMap<String, String>,
    /// The pack's tone, narrative style and story goal for the GM, `gm_brief` in `pack.yaml` as
    /// written. Left out when the pack has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gm_brief: String,
}

/// The structured content of an `/mcp` tool result, sent from the host to an MCP GM client:
/// every message sent this GM since its last call, then every message the call's command sent
/// it, in order, its reply last.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResult {
    pub messages: Vec<HostMessage>,
    /// Older messages from between calls were dropped past the host's caps. Left out when none
    /// were.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_missed_truncated: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_ignore_unknown_fields_and_round_trip() {
        fn assert_reencodes<
            T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
        >(
            s: &str,
        ) {
            let v: T = serde_json::from_str(s).unwrap();
            let back: T = serde_json::from_value(serde_json::to_value(&v).unwrap()).unwrap();
            assert_eq!(back, v);
        }
        assert_reencodes::<HostStatus>(
            r#"{"presence":{"players":1,"actors_present":["rowan"],"x":1},"world_time":10,"round_index":1,"state_rev":2,"pack_rev":"p","last_round_at":"t","queued":[{"id":"q1","actor":"rowan","verb":"wait","x":1}],"actors":[{"id":"rowan","place":"docks_shop","x":1}],"waiting_on":[],"pack":{"menu":[],"control_types":{},"places":{},"cast":{},"x":1},"x":1}"#,
        );
        assert_reencodes::<CommitPayload>(
            r#"{"state_rev":3,"changed_keys":["d"],"journal_path":null,"rolls":[{"total":8,"success_at":7,"outcome":"partial","x":1}],"x":1}"#,
        );
        let m =
            serde_json::from_str(r#"{"actor":"a","verb":"m","target":"t","to":["b"]}"#).unwrap();
        let c: QueueArgs = parse_args(Some(&m)).unwrap();
        assert_eq!(c.actor_id.as_deref(), Some("a"));
        assert_eq!(c.verb_id.as_deref(), Some("m"));
        assert_eq!(c.target.as_deref(), Some("t"));
        assert_eq!(c.message_to, Some(vec!["b".to_string()]));
        let nested =
            serde_json::from_str(r#"{"actor":"a","verb":"m","args":{"to":["b"]}}"#).unwrap();
        assert!(parse_args::<QueueArgs>(Some(&nested)).is_err());
    }

    #[test]
    fn an_intent_call_names_only_the_set_fields() {
        let call = |raw: &str| {
            let args = serde_json::from_str(raw).unwrap();
            serde_json::to_string(&parse_args::<QueueArgs>(Some(&args)).unwrap()).unwrap()
        };
        let bare = r#"{"actor":"mira","verb":"restock_lamp_oil"}"#;
        assert_eq!(call(bare), bare);
        let aimed = r#"{"actor":"rowan","verb":"travel","target":"docks_street"}"#;
        assert_eq!(call(aimed), aimed);
    }

    #[test]
    fn missing_arguments_are_an_empty_object() {
        let args = |raw: &str| serde_json::from_str::<Map<String, Value>>(raw).unwrap();
        let read = parse_args::<PerceiveArgs>(Some(&args(r#"{"scope":{"actor":"rowan"}}"#)));
        let scope = PerceiveScope::Actor("rowan".into());
        assert_eq!(read.unwrap().scope, Some(scope));
        assert_eq!(parse_args::<PerceiveArgs>(None).unwrap().scope, None);
        let extra = args(r#"{"scope":"world","focus":"place"}"#);
        assert!(parse_args::<PerceiveArgs>(Some(&extra)).is_err());
        assert!(parse_args::<CommitArgs>(None).is_err());
        assert!(parse_args::<SayArgs>(None).is_err());
    }
}
