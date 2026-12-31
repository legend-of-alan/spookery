//! The GM's command arguments, the payloads of its `perceive` and `status` replies, and what a
//! `round` tells it.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{AreaActor, ExitView, ItemStack, MeterView, Outcome, Refusal};

/// Deserialize a command's arguments. The argument types decide what is required.
pub fn parse_args<T: DeserializeOwned>(args: &Map<String, Value>) -> Result<T, serde_json::Error> {
    serde_json::from_value(Value::Object(args.clone()))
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

/// What a `perceive` reads: the whole world, one area, or what one actor sees. On the wire it
/// is `"world"`, `{"area": "<id>"}` or `{"actor": "<id>"}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(inline))]
#[serde(rename_all = "lowercase")]
pub enum PerceiveScope {
    World,
    Area(String),
    Actor(String),
}

/// The payload of the reply to a `perceive` of one area, sent from the host to a GM client: the
/// area as it is, whatever the actors there can see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AreaView {
    #[serde(rename = "area")]
    pub area_id: String,
    pub name: String,
    /// The prose of the area, from its area file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Every exit that exists, even one not yet revealed to any actor. An exit whose `if` asks about
    /// the actor who takes it reads as locked.
    pub exits: Vec<ExitView>,
    /// The actors in the area, in id order.
    pub actors: Vec<AreaActor>,
    /// The items lying in the area.
    pub items: Vec<ItemStack>,
    /// The area's own meters, without hidden ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meters: Vec<MeterView>,
    /// The staging only the GM reads, `gm_notes` in the area's file, cut at 800 characters.
    /// Left out when the area has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gm_notes: Option<String>,
}

/// The payload of the reply to a `perceive` of the whole world, sent from the host to a GM
/// client: the world's meters, without hidden ones, and every area that exists, in id order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WorldView {
    pub world_meters: Vec<MeterView>,
    pub areas: Vec<WorldAreaSummary>,
}

/// An area and every exit that exists there, in `WorldView`, sent from the host to a GM
/// client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WorldAreaSummary {
    pub id: String,
    pub name: String,
    pub exits: Vec<ExitView>,
}

/// Who hears a say: everyone in the session, everyone in one area, or one actor. On the wire
/// it is `"session"`, `{"area": "<id>"}` or `{"actor": "<id>"}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(inline))]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    Session,
    Area(String),
    Actor(String),
}

/// The `say` command arguments of a player or the GM, sent from a client to the host. Only
/// the GM may set `as`, the bare id of an NPC to speak as, and may then leave out `to`: the
/// NPC's area hears it.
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
    /// Older missed messages were dropped past the host's caps, in the `status` reply to a GM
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
    /// The id of the area the actor is in.
    #[serde(rename = "area")]
    pub area_id: String,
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
/// `RoundReport`, sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ShowEffect {
    pub text: String,
    #[serde(rename = "recipients")]
    pub recipient_ids: Vec<String>,
}

/// One queued verb a round refused. Part of `RoundReport`, sent from the host to a GM client.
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

/// One player's verb that a round ran, refused or ended. A verb that takes time is in the round
/// that starts it and the round that ends it. Part of `RoundReport`, sent from the host to a GM
/// client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PlayerVerb {
    #[serde(rename = "actor")]
    pub actor_id: String,
    #[serde(rename = "verb")]
    pub verb_id: String,
}

/// One habit and the score its factors added up to in a round. Part of `NpcDecision`, sent from the
/// host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HabitScore {
    #[serde(rename = "habit")]
    pub habit_id: String,
    pub score: i64,
}

/// Why an NPC's habits left its choice open: none of them could run, or two or more shared the top
/// score. Part of `NpcDecision`, sent from the host to a GM client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum NpcDecisionReason {
    NoHabit,
    Tie,
}

/// A choice an NPC's habits left open in a round, beside a claimed player. Part of `RoundReport`,
/// sent from the host to a GM client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NpcDecision {
    #[serde(rename = "actor")]
    pub actor_id: String,
    #[serde(rename = "area")]
    pub area_id: String,
    pub reason: NpcDecisionReason,
    /// The habits that share the top score. Left out when no habit could run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_habits: Vec<HabitScore>,
    /// The one of `top_habits` the engine picked, which it tried in the same round.
    #[serde(rename = "chosen", default, skip_serializing_if = "Option::is_none")]
    pub chosen_habit_id: Option<String>,
}

/// Whether a changed key of the component `component_id` only counts an actor's acts, which gives
/// the GM nothing to narrate.
pub fn is_act_count(component_id: &str) -> bool {
    matches!(
        component_id,
        "last_act_round" | "idle_acts_this_window" | "live_acts_this_window"
    )
}

/// What one round did, in the GM's copy of its `round` message, sent from the host to a GM client.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RoundReport {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_verbs: Vec<PlayerVerb>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rolls: Vec<Roll>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dice: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub show_effects: Vec<ShowEffect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<RefusedVerb>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub npc_decisions: Vec<NpcDecision>,
    /// Everything the round did besides count acts came of habits the engine ran and the change
    /// rules they fired. Left out when something else did, or nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_engine_habits_only: bool,
}

/// One roll in `RoundReport`, sent from the host to a GM client. Its dice are in the report's
/// `dice` lines.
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

/// Part of a GM connection's `login`, sent from the host to a GM client.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PackSummary {
    pub menu: Vec<MenuRow>,
    pub control_types: std::collections::BTreeMap<String, ControlType>,
    pub areas: std::collections::BTreeMap<String, String>,
    pub cast: std::collections::BTreeMap<String, String>,
    /// The pack's tone, narrative style and story goal for the GM, `gm_brief` in `pack.yaml` as
    /// written. Left out when the pack has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gm_brief: String,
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
            r#"{"presence":{"players":1,"actors_present":["rowan"],"x":1},"world_time":10,"round_index":1,"state_rev":2,"pack_rev":"p","last_round_at":"t","queued":[{"id":"q1","actor":"rowan","verb":"wait","x":1}],"actors":[{"id":"rowan","area":"docks_shop","x":1}],"x":1}"#,
        );
        assert_reencodes::<RoundReport>(
            r#"{"player_verbs":[{"actor":"rowan","verb":"wait","x":1}],"changed_keys":["d"],"rolls":[{"total":8,"success_at":7,"outcome":"partial","x":1}],"npc_decisions":[{"actor":"mira","area":"docks_shop","reason":"tie","top_habits":[{"habit":"sweep","score":2,"x":1}],"chosen":"sweep","x":1}],"is_engine_habits_only":true,"x":1}"#,
        );
        let m =
            serde_json::from_str(r#"{"actor":"a","verb":"m","target":"t","to":["b"]}"#).unwrap();
        let c: QueueArgs = parse_args(&m).unwrap();
        assert_eq!(c.actor_id.as_deref(), Some("a"));
        assert_eq!(c.verb_id.as_deref(), Some("m"));
        assert_eq!(c.target.as_deref(), Some("t"));
        assert_eq!(c.message_to, Some(vec!["b".to_string()]));
        let nested =
            serde_json::from_str(r#"{"actor":"a","verb":"m","args":{"to":["b"]}}"#).unwrap();
        assert!(parse_args::<QueueArgs>(&nested).is_err());
    }

    #[test]
    fn an_intent_call_names_only_the_set_fields() {
        let call = |raw: &str| {
            let args = serde_json::from_str(raw).unwrap();
            serde_json::to_string(&parse_args::<QueueArgs>(&args).unwrap()).unwrap()
        };
        let bare = r#"{"actor":"mira","verb":"restock_lamp_oil"}"#;
        assert_eq!(call(bare), bare);
        let aimed = r#"{"actor":"rowan","verb":"travel","target":"docks_street"}"#;
        assert_eq!(call(aimed), aimed);
    }

    #[test]
    fn the_argument_types_decide_what_is_required() {
        let args = |raw: &str| serde_json::from_str::<Map<String, Value>>(raw).unwrap();
        let read = parse_args::<PerceiveArgs>(&args(r#"{"scope":{"actor":"rowan"}}"#));
        let scope = PerceiveScope::Actor("rowan".into());
        assert_eq!(read.unwrap().scope, Some(scope));
        assert_eq!(parse_args::<PerceiveArgs>(&Map::new()).unwrap().scope, None);
        let extra = args(r#"{"scope":"world","focus":"area"}"#);
        assert!(parse_args::<PerceiveArgs>(&extra).is_err());
        assert!(parse_args::<SayArgs>(&Map::new()).is_err());
    }
}
