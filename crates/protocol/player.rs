//! The view a player sees, also the reply to the GM's `perceive` of one actor.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{AreaActor, Rotation};

/// Sent from the host to a player client as the `actor_view` payload and to a GM client as the reply
/// to a `perceive` of one actor. Always written `protocol::ActorView`: the engine's `View` is what
/// the host renders this from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ActorView {
    #[serde(rename = "viewer")]
    pub viewer_id: String,
    /// The area the viewer is in, with the exits they see there.
    pub area: AreaSummary,
    /// The viewer's tile: its `x`, `y` and elevation.
    pub position: [i32; 3],
    pub rotation: Rotation,
    /// The prose of the viewer's area, from its area file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// What keeps the viewer busy and until when, such as `chanting until tick 1300`.
    /// Empty when they are free.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub busy: String,
    /// The actors in the viewer's area, the viewer included.
    pub actors: Vec<AreaActor>,
    pub notes: Vec<NoteView>,
    /// The items lying in the viewer's area.
    pub items: Vec<ItemStack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items_carried: Vec<ItemStack>,
    /// Which of `items_carried` the viewer has equipped: equipment slot to item id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub equipment: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meters: Vec<MeterView>,
    /// The world's meters this viewer may see, at their current values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub world_meters: Vec<MeterView>,
    pub habits: Vec<String>,
    /// The areas `area.exits` go to that the viewer's `map` knows, each with the exits the
    /// viewer saw there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nearby: Vec<AreaSummary>,
}

/// A way out of an area, in an `AreaSummary`, an `AreaView` or a `WorldAreaSummary`, sent from the
/// host to a client. `id` is what a verb's `exit` target names. `name` is what a player reads for
/// the exit, such as `stairs` or `Docks Street`. `tile` is where an actor stands to take it.
/// `area` and `area_name` are where it goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExitView {
    pub id: String,
    pub name: String,
    pub tile: [i32; 2],
    #[serde(rename = "area")]
    pub area_id: String,
    pub area_name: String,
    pub locked: bool,
}

/// Part of an `ActorView`, sent from the host to a player client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NoteView {
    pub id: String,
    #[serde(rename = "to")]
    pub to_ids: Vec<String>,
    #[serde(rename = "area", default, skip_serializing_if = "Option::is_none")]
    pub area_id: Option<String>,
    pub text: String,
}

/// Part of an `ActorView` or an `AreaView`, sent from the host to a client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ItemStack {
    pub id: String,
    pub count: u32,
    /// Where it lies, for an item on the floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<[i32; 2]>,
    /// The item's name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

/// Part of an `ActorView`, an `AreaView` or a `WorldView`, sent from the host to a client.
/// `name` is the pack's name for the meter, left out when it gives none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MeterView {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub value: i64,
    pub max: i64,
}

/// One change of a `changes` payload, sent from the host to a player client. `component`
/// names what changed, such as `meter`, `item` or `area`. `entity` is whose it is as a
/// rule's `of` names it: an actor id, `area:<id>`, `story:<id>` or `world`.
/// `entity_name` is that actor's, area's or story's name. `entry` is which one of the
/// entity's, such as the meter or item id, and `entry_name` the item's or meter's name, or for
/// `area` the name of the area moved to. `before` and `after` are left out when there was none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ChangeView {
    #[serde(rename = "component")]
    pub component_id: String,
    #[serde(rename = "entity")]
    pub entity_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub entity_name: String,
    #[serde(rename = "entry", default, skip_serializing_if = "String::is_empty")]
    pub entry_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub entry_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<ChangeValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<ChangeValue>,
}

/// One side of a `ChangeView`, written as the JSON value it is: a number, text, a true or false value or a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum ChangeValue {
    Number(i64),
    Text(String),
    Bool(bool),
    List(Vec<String>),
}

impl ChangeValue {
    /// The text, when this is text.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            ChangeValue::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The number, when this is a number.
    pub fn as_number(&self) -> Option<i64> {
        match self {
            ChangeValue::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// Whether this is a list that holds `id`.
    pub fn contains(&self, id: &str) -> bool {
        matches!(self, ChangeValue::List(ids) if ids.iter().any(|listed| listed == id))
    }
}

/// One command of a `help` reply. `id` is the command, as a player types it. `target` is what
/// it takes: `none`, `actor`, `area`, `exit`, `tile` or `item`. `names` lists what the player can
/// name for it now, by the names they read, and is empty for a `tile`. `scope` is the id of the
/// cast member or item whose verb this is, reached by naming them, and then `names` holds its
/// name alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CommandView {
    pub id: String,
    pub target: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    #[serde(rename = "scope", default, skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<String>,
}

/// Part of an `ActorView`, as its `area` and each of `nearby`, and of a `map` reply, sent from the
/// host to a client: its id, its name and the exits the viewer may see there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AreaSummary {
    #[serde(rename = "area")]
    pub area_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exits: Vec<ExitView>,
}

/// Whether `text` is `candidate`, ignoring case and outer spaces.
pub fn is_named(text: &str, candidate: &str) -> bool {
    text.trim().to_lowercase() == candidate.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use crate::HostPayload;

    #[test]
    fn a_view_ignores_unknown_fields() {
        let json = r#"{"kind":"actor_view","viewer":"rowan","area":{"area":"shop","name":"Shop"},"position":[0,0,0],"rotation":"s","actors":[],"notes":[],"items":[{"id":"oil","count":1,"extra":true}],"habits":[],"future":1}"#;
        assert!(matches!(
            serde_json::from_str(json),
            Ok(HostPayload::ActorView(_))
        ));
    }

    #[test]
    fn a_view_keeps_its_field_order() {
        let json = r#"{"kind":"actor_view","viewer":"rowan","area":{"area":"shop","name":"Shop"},"position":[1,2,0],"rotation":"ne","description":"b","busy":"s","actors":[{"id":"rowan","name":"Rowan","position":[1,2,0],"rotation":"ne"}],"notes":[],"items":[],"habits":[]}"#;
        let view: HostPayload = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&view).unwrap(), json);
    }
}
