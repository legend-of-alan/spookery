//! What the pack says about one item, and the slots equipment goes in.

use serde::Deserialize;

pub struct Def {
    /// The name a player reads, the id when the pack gives none.
    pub name: String,
    pub tags: Vec<String>,
    /// The slot an actor equips it in, `None` when it is not equipment.
    pub equipment_slot: Option<EquipmentSlot>,
    /// Prose about the item, empty when the pack gives none.
    pub examine_text: String,
}

/// Where an actor equips an item, in the order equipment is drawn and its rules are tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentSlot {
    Legs,
    Body,
    Head,
    Weapon,
    Accessory,
}

impl EquipmentSlot {
    pub(crate) const ALL: [Self; 5] = [
        Self::Legs,
        Self::Body,
        Self::Head,
        Self::Weapon,
        Self::Accessory,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Legs => "legs",
            Self::Body => "body",
            Self::Head => "head",
            Self::Weapon => "weapon",
            Self::Accessory => "accessory",
        }
    }

    /// Whether a client draws what is in the slot over the actor.
    pub(crate) fn is_drawn(self) -> bool {
        self != Self::Accessory
    }
}
