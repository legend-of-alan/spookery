//! The one envelope every connection sends and receives, its payloads, the command table, and
//! the reconnect window.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    ActorView, AreaSummary, AreaView, Audience, ChangeView, ClientMessage, CommandView,
    HostMessage, HostStatus, Outcome, PackSummary, Refusal, RoundReport, Speaker, WorldView,
};

/// The wire version the login announces.
pub const VERSION: u32 = 22;

/// The reconnect window: how long the host holds a claim after its connection drops, so the
/// player or the GM can come back with its token.
pub const RECONNECT_WINDOW: Duration = Duration::from_secs(5 * 60);

/// One message on a connection's stream. `id` is chosen by the client and comes back as
/// `reply_to` on the reply. `seq` is set by the host from its one counter, on
/// everything it sends but the login. The payload is nested, so its fields never clash with
/// these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Message<Payload> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    pub payload: Payload,
}

/// Sent from a client to the host: one command, named by `kind`, and its arguments. Each
/// command reads `args` as its own argument type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClientPayload {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub args: Map<String, Value>,
}

impl ClientMessage {
    /// A client message with `id` and `command`. Panics when `args` is not a JSON object.
    pub fn new(id: &str, command: &str, args: Value) -> Self {
        let Value::Object(args) = args else {
            panic!("{command} arguments are not an object");
        };
        Self {
            id: Some(id.to_string()),
            seq: None,
            reply_to: None,
            payload: ClientPayload {
                kind: command.to_string(),
                args,
            },
        }
    }
}

/// Sent from the host to a client. A client ignores a kind or a field it does not know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostPayload {
    /// The first message on a connection, and the only one with no `seq`. On a player connection,
    /// `open` lists the PCs nobody holds, `taken` the PCs held right now, and `pc_names`
    /// each one's name by id. On a GM connection that took the free GM claim, `token` takes
    /// that claim back after a dropped connection. A GM connection's login also carries `pack`,
    /// the menu, each cast entry's control type, the area and cast prose, and `gm_brief`.
    Login {
        version: u32,
        commands: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        token: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        open: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        taken: Vec<String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        pc_names: BTreeMap<String, String>,
        /// On a GM connection only, and left out on a player connection.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pack: Option<PackSummary>,
        /// The pack's assets.
        asset_bundle: AssetBundle,
    },
    /// The reply to `claim`. `token` takes this PC back after a dropped connection.
    /// `round_index` and `world_time` are the world's round and tick. A new claim carries
    /// `scrollback`, the speech this PC heard before, oldest first. A claim by token carries
    /// `missed_messages`, the messages sent to this PC after the `last_seq` it named, and
    /// `is_missed_truncated` when older ones were dropped past the host's caps.
    Claimed {
        #[serde(rename = "actor")]
        actor_id: String,
        token: String,
        #[serde(default)]
        round_index: u64,
        #[serde(default)]
        world_time: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        scrollback: Vec<Speech>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        missed_messages: Vec<HostMessage>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_missed_truncated: bool,
    },
    Released,
    /// Sent to the GM whenever a claim starts or ends.
    Presence {
        actors_present: Vec<String>,
    },
    Refused(Refusal),
    Queued {
        intent: String,
        #[serde(rename = "actor")]
        actor_id: String,
        #[serde(rename = "verb")]
        verb_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    Say(Speech),
    /// One round. Every claim gets it: each claimed PC's player and the GM. An empty tick, which
    /// changes only the clock, sends players nothing, and the GM only a due NPC decision, so
    /// `round_index` may skip.
    Round {
        round_index: u64,
        world_time: u64,
        /// In the GM's copy only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        report: Option<RoundReport>,
    },
    /// A player's own attempt outcome. No faces: the GM reads those in its `round`.
    AttemptOutcome {
        outcome: Outcome,
    },
    /// The GM's reply to `status`.
    Status(Box<HostStatus>),
    ActorView(Box<ActorView>),
    /// The GM's reply to a `perceive` of one area.
    AreaView(AreaView),
    /// The GM's reply to a `perceive` of the whole world.
    WorldView(WorldView),
    /// One text a rule shows this player. The client decides how to present it.
    Text {
        text: String,
    },
    /// The changes one round showed `viewer`, in the order they happened.
    Changes {
        #[serde(rename = "viewer")]
        viewer_id: String,
        changes: Vec<ChangeView>,
    },
    /// The reply to `help`: the commands this player can use now.
    Help {
        commands: Vec<CommandView>,
    },
    /// The reply to `map`: each area this player visited.
    Map {
        areas: Vec<AreaSummary>,
    },
}

/// The longest asset bundle a host serves and a client downloads, 256 MiB.
pub const ASSET_BUNDLE_CAP_BYTES: u64 = 256 << 20;

/// Part of a `login`, sent from the host to a client: where to get the pack's assets as one file, a
/// GET on the game port. The same assets always have the same `hash`, so a client that has the
/// file under it needs no download.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AssetBundle {
    /// The BLAKE2s-256 of the file, as 64 lowercase hex digits.
    pub hash: String,
    /// The path to GET on the game port, `/assets/<hash>`.
    pub url: String,
    /// How long the file is.
    pub bytes: u64,
}

/// One line of speech. The GM's copy lists its `recipient_ids`; a player's copy does not.
/// `from_name` is the speaking actor's name, left out when the GM speaks as itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Speech {
    pub from: Speaker,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from_name: String,
    pub to: Audience,
    /// Who actually heard it: the ids of the claimed actors that `to` reached when it was said,
    /// plus a claimed speaker. `to` is who the speaker addressed; this is who was there, kept
    /// because claims and areas change later. Empty on a player's copy.
    #[serde(rename = "recipients", default, skip_serializing_if = "Vec::is_empty")]
    pub recipient_ids: Vec<String>,
    pub text: String,
}

/// Which role may send a command: a player, who claims a PC, or the GM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Pc,
    Gm,
}

/// One built-in command, by the `kind` a client message sends. A player also has the pack's
/// verbs as commands.
pub struct Command {
    pub id: &'static str,
    pub role: Role,
}

impl Command {
    const fn new(id: &'static str, role: Role) -> Self {
        Self { id, role }
    }
}

/// Every built-in command, in login order.
pub const COMMANDS: &[Command] = &[
    Command::new("claim", Role::Pc),
    Command::new("release", Role::Pc),
    Command::new("say", Role::Pc),
    Command::new("look", Role::Pc),
    Command::new("help", Role::Pc),
    Command::new("map", Role::Pc),
    Command::new("cancel", Role::Pc),
    Command::new("status", Role::Gm),
    Command::new("perceive", Role::Gm),
    Command::new("queue", Role::Gm),
    Command::new("say", Role::Gm),
    Command::new("release", Role::Gm),
    Command::new("claim", Role::Gm),
];

/// Whether `kind` is a built-in command for `role`.
pub fn is_built_in(role: Role, kind: &str) -> bool {
    COMMANDS
        .iter()
        .any(|command| command.role == role && command.id == kind)
}

/// A player's `claim` arguments: a free PC, or the token of a claim this player held before
/// and the last `seq` it read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged, deny_unknown_fields)]
pub enum ClaimArgs {
    Actor {
        #[serde(rename = "actor")]
        actor_id: String,
    },
    Token(TokenClaimArgs),
}

/// `claim` arguments that take back a claim held before: its token and the last `seq` read.
/// The GM's `claim` takes only these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TokenClaimArgs {
    pub token: String,
    /// The last `seq` the client read. A missing `last_seq` means 0, so the reply
    /// catches up on everything the claim still keeps.
    #[serde(default)]
    pub last_seq: u64,
}

/// A pack verb's arguments, sent by a player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct VerbArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// The arguments of a command that takes none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

impl HostMessage {
    /// One JSON text, the payload nested.
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).expect("host message")
    }
}

/// The JSON Schema of a client message, published as `schema/client.json`. Its `$defs`
/// also hold each command's `args`, named after the type that reads them.
#[cfg(feature = "schema")]
pub fn generate_client_schema() -> schemars::Schema {
    let mut generator = schemars::SchemaGenerator::default();
    generator.subschema_for::<ClaimArgs>();
    generator.subschema_for::<VerbArgs>();
    generator.subschema_for::<NoArgs>();
    generator.subschema_for::<crate::SayArgs>();
    generator.subschema_for::<crate::PerceiveArgs>();
    generator.subschema_for::<crate::QueueArgs>();
    generator.into_root_schema_for::<ClientMessage>()
}

/// The JSON Schema of a host message, published as `schema/host.json`.
#[cfg(feature = "schema")]
pub fn generate_host_schema() -> schemars::Schema {
    schemars::SchemaGenerator::default().into_root_schema_for::<HostMessage>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_payload_is_a_kind_and_its_args() {
        let message: ClientMessage = serde_json::from_str(
            r#"{"id":"c8","payload":{"kind":"travel","args":{"target":"x"}}}"#,
        )
        .unwrap();
        assert_eq!(message.payload.kind, "travel");
        let args: VerbArgs = serde_json::from_value(Value::Object(message.payload.args)).unwrap();
        assert_eq!(args.target.as_deref(), Some("x"));
        let bare: ClientMessage = serde_json::from_str(r#"{"payload":{"kind":"wait"}}"#).unwrap();
        assert!(bare.payload.args.is_empty());
        assert!(
            serde_json::from_str::<ClientMessage>(r#"{"payload":{"kind":"w","x":1}}"#).is_err()
        );
    }

    #[test]
    fn a_claim_names_an_actor_or_a_token() {
        let read = |text: &str| serde_json::from_str::<ClaimArgs>(text);
        let actor = ClaimArgs::Actor {
            actor_id: "rowan".into(),
        };
        assert_eq!(read(r#"{"actor":"rowan"}"#).unwrap(), actor);
        let token = ClaimArgs::Token(TokenClaimArgs {
            token: "t1".into(),
            last_seq: 4,
        });
        assert_eq!(read(r#"{"token":"t1","last_seq":4}"#).unwrap(), token);
        assert!(read(r#"{"actor":"rowan","token":"t1"}"#).is_err());
        assert!(read(r#"{"actor":"rowan","last_seq":4}"#).is_err());
        assert!(read("{}").is_err());
    }

    /// Writes this build's schema to a temp dir when the published one differs.
    #[test]
    fn the_published_schema_matches_this_build() {
        let published_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schema");
        for (file, schema) in [
            ("client.json", generate_client_schema()),
            ("host.json", generate_host_schema()),
        ] {
            let published = std::fs::read_to_string(published_dir.join(file)).unwrap_or_default();
            let published: Option<Value> = serde_json::from_str(&published).ok();
            if published.as_ref() == Some(schema.as_value()) {
                continue;
            }
            let build_schema_dir =
                std::env::temp_dir().join(format!("spook-schema-{}", std::process::id()));
            std::fs::create_dir_all(&build_schema_dir).unwrap();
            let build_schema_path = build_schema_dir.join(file);
            let text = serde_json::to_string_pretty(&schema).unwrap() + "\n";
            std::fs::write(&build_schema_path, text).unwrap();
            panic!(
                "schema/{file} is not this build's; copy {} over it",
                build_schema_path.display()
            );
        }
    }

    #[test]
    fn a_login_has_no_seq() {
        let login = HostMessage {
            id: None,
            seq: None,
            reply_to: None,
            payload: HostPayload::Login {
                version: VERSION,
                commands: vec!["claim".into()],
                token: String::new(),
                open: vec!["rowan".into()],
                taken: vec!["wren".into()],
                pc_names: BTreeMap::new(),
                pack: None,
                asset_bundle: AssetBundle {
                    hash: "ab12".into(),
                    url: "/assets/ab12".into(),
                    bytes: 9,
                },
            },
        };
        assert_eq!(
            login.to_text(),
            r#"{"payload":{"kind":"login","version":22,"commands":["claim"],"open":["rowan"],"taken":["wren"],"asset_bundle":{"hash":"ab12","url":"/assets/ab12","bytes":9}}}"#
        );
        let released = HostMessage {
            payload: HostPayload::Released,
            ..login
        };
        assert_eq!(released.to_text(), r#"{"payload":{"kind":"released"}}"#);
    }
}
