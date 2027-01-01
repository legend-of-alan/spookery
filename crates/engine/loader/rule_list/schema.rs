//! Typed YAML for a rule. Serde picks the effect and cond variants.

use std::fmt;

use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use serde_saphyr::Spanned;
use spookery_protocol::{CollisionLayer, Rotation};

use crate::game::pack_defs::entity::{ActorId, AreaId};
use crate::game::pack_defs::grid::Position;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct RuleYaml {
    pub(super) id: Spanned<String>,
    pub(super) when: Spanned<WhenYaml>,
    #[serde(rename = "if")]
    pub(super) if_: Option<IfYaml>,
    #[serde(default)]
    pub(super) factors: Vec<FactorYaml>,
    pub(super) cost: Option<CostYaml>,
    pub(super) start: Option<ActionStartYaml>,
    pub(super) end: Option<ActionEndYaml>,
    /// Ticks the actor stays busy after the end.
    #[serde(default)]
    pub(super) cooldown_ticks: u64,
    /// Whether the actor may cancel the action while it is under way.
    #[serde(default)]
    pub(super) cancellable: bool,
    /// `let:`: each id and its number. A map keeps no order, so `compiler::compile_rule` sorts the
    /// numbers by where they are written; an id written twice is the YAML's duplicate key.
    #[serde(rename = "let", default)]
    pub(super) lets: std::collections::BTreeMap<String, Spanned<ExprYaml>>,
    pub(super) attempt: Option<AttemptYaml>,
    #[serde(rename = "do", default)]
    pub(super) do_: Vec<EffectYaml>,
    #[serde(default)]
    pub(super) success: Vec<EffectYaml>,
    #[serde(default)]
    pub(super) partial: Vec<EffectYaml>,
    #[serde(default)]
    pub(super) miss: Vec<EffectYaml>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum WhenYaml {
    Word(String),
    Map(Box<WhenMapYaml>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WhenMapYaml {
    #[serde(rename = "verb")]
    pub verb_id: Option<String>,
    pub target: Option<String>,
    pub change: Option<ChangeYaml>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChangeYaml {
    #[serde(rename = "arrive")]
    pub arrive_area_id: Option<String>,
    #[serde(rename = "leave")]
    pub leave_area_id: Option<String>,
    pub subject: Option<String>,
    #[serde(rename = "meter")]
    pub meter_id: Option<String>,
    pub crosses: Option<String>,
    #[serde(rename = "flag")]
    pub flag_id: Option<String>,
    pub becomes: Option<bool>,
    #[serde(rename = "item")]
    pub item_id: Option<String>,
    pub gained: Option<bool>,
    pub lost: Option<bool>,
}

pub(super) enum IfYaml {
    List(Vec<CondYaml>),
    One(Box<CondYaml>),
}

impl<'de> Deserialize<'de> for IfYaml {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct IfVisitor;

        impl<'de> Visitor<'de> for IfVisitor {
            type Value = IfYaml;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("one condition or a list of conditions")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<IfYaml, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut list = Vec::new();
                while let Some(cond) = seq.next_element()? {
                    list.push(cond);
                }
                Ok(IfYaml::List(list))
            }

            fn visit_map<A>(self, map: A) -> Result<IfYaml, A::Error>
            where
                A: MapAccess<'de>,
            {
                let cond = CondYaml::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(IfYaml::One(Box::new(cond)))
            }
        }

        deserializer.deserialize_any(IfVisitor)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FactorYaml {
    pub weight: Spanned<ExprYaml>,
    #[serde(rename = "if")]
    pub if_: Option<IfYaml>,
}

/// One cond; its one key names the cond.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub(in crate::loader) enum CondYaml {
    HasItem(HasItemYaml),
    Meter(MeterCondYaml),
    Flag(FlagCondYaml),
    At(AtYaml),
    Cycle(CycleYaml),
    Players(PlayersYaml),
    NoteExists(String),
    Equipped(EquipmentYaml),
    TileTag(TileTagYaml),
    Within(WithinYaml),
    LineClear(LineClearYaml),
    All(Vec<CondYaml>),
    Any(Vec<CondYaml>),
    Not(Box<CondYaml>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct HasItemYaml {
    pub(super) subject: Spanned<String>,
    pub(super) id: String,
    /// How many the subject holds at least; 1 when left out.
    pub(super) count: Option<Spanned<ExprYaml>>,
}

/// Item `id` on `subject`: what `equipped` asks about, and what `equip` and `unequip` change.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct EquipmentYaml {
    pub(super) subject: Spanned<String>,
    pub(super) id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct MeterCondYaml {
    pub(super) of: Spanned<String>,
    pub(super) id: String,
    pub(super) op: String,
    pub(super) value: Spanned<ExprYaml>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct FlagCondYaml {
    pub(super) of: Spanned<String>,
    pub(super) id: String,
    #[serde(rename = "is")]
    pub(super) is_: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct AtYaml {
    pub(super) subject: Spanned<String>,
    #[serde(rename = "area")]
    pub(super) area_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct CycleYaml {
    pub(super) id: String,
    pub(super) from: Spanned<ExprYaml>,
    pub(super) to: Spanned<ExprYaml>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct PlayersYaml {
    pub(super) op: String,
    pub(super) value: Spanned<ExprYaml>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct TileTagYaml {
    /// `self` or `target`; `self` when left out.
    pub(super) of: Option<Spanned<String>>,
    pub(super) tag: String,
}

/// `from` is `self` and `to` is `target` when left out.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct WithinYaml {
    pub(super) from: Option<Spanned<String>>,
    pub(super) to: Option<Spanned<String>>,
    pub(super) tiles: Spanned<ExprYaml>,
}

/// `from` is `self` and `to` is `target` when left out.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct LineClearYaml {
    pub(super) from: Option<Spanned<String>>,
    pub(super) to: Option<Spanned<String>>,
    pub(super) layer: CollisionLayer,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct CostYaml {
    pub(super) ticks: Option<Spanned<ExprYaml>>,
    #[serde(default)]
    pub(super) meters: CountsYaml,
    #[serde(default)]
    pub(super) items: CountsYaml,
}

/// Counts by key under a cost. A plain map, so each count keeps its line.
pub(super) type CountsYaml = std::collections::BTreeMap<String, Spanned<ExprYaml>>;

/// The start of an action. Its cost is the rule's `cost`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActionStartYaml {
    #[serde(default)]
    pub counts_as_act: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActionEndYaml {
    pub cost: Option<CostYaml>,
    #[serde(default)]
    pub counts_as_act: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AttemptYaml {
    pub total: Spanned<ExprYaml>,
    pub success_at: Spanned<ExprYaml>,
    pub partial_at: Option<Spanned<ExprYaml>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum ExprYaml {
    Literal(i64),
    Text(String),
}

/// One effect under a dash; its one key names the effect.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub(super) enum EffectYaml {
    Meter(MeterEffectYaml),
    Flag(FlagEffectYaml),
    Modifier(ModifierEffectYaml),
    Move(MoveYaml),
    Note(NoteYaml),
    Show(ShowYaml),
    Memory(MemoryYaml),
    Item(ItemEffectYaml),
    Equip(EquipmentYaml),
    Unequip(EquipmentYaml),
    Attempt(AttemptEffectYaml),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MeterEffectYaml {
    pub of: Spanned<String>,
    pub id: String,
    pub add: Option<Spanned<ExprYaml>>,
    pub set: Option<Spanned<ExprYaml>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FlagEffectYaml {
    pub of: Spanned<String>,
    pub id: String,
    pub value: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModifierEffectYaml {
    pub to: Spanned<String>,
    pub id: String,
    pub add: Spanned<ExprYaml>,
    /// How long this application lasts, 1 or more.
    pub ticks: Spanned<ExprYaml>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MoveYaml {
    pub to: Option<String>,
    pub via: Option<String>,
    pub position: Option<Position>,
    pub rotation: Option<Rotation>,
    #[serde(default)]
    pub teleport: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::loader) struct NoteYaml {
    pub id: String,
    #[serde(rename = "to", default)]
    pub to_ids: Vec<ActorId>,
    #[serde(rename = "area")]
    pub area_id: Option<AreaId>,
    pub text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ShowYaml {
    pub to: Option<String>,
    pub text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MemoryYaml {
    pub to: Spanned<String>,
    pub text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemEffectYaml {
    pub of: Spanned<String>,
    /// Where in a named area the item lies.
    #[serde(rename = "tile")]
    pub position: Option<Position>,
    pub id: String,
    pub add: Spanned<ExprYaml>,
    pub max: Option<Spanned<ExprYaml>>,
}

/// A nested `attempt:`: `by` (`self` when left out) rolls `total` against `success_at`, and the
/// outcome picks one of the lists, any of which may be left out.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AttemptEffectYaml {
    pub by: Option<Spanned<String>>,
    pub total: Spanned<ExprYaml>,
    pub success_at: Spanned<ExprYaml>,
    pub partial_at: Option<Spanned<ExprYaml>>,
    #[serde(default)]
    pub success: Vec<EffectYaml>,
    #[serde(default)]
    pub partial: Vec<EffectYaml>,
    #[serde(default)]
    pub miss: Vec<EffectYaml>,
}
