//! What the pack says about one item, gear included.

pub struct Def {
    /// The name a player reads, the id when the pack gives none.
    pub name: String,
    pub tags: Vec<String>,
    /// The slot it is equipped in when it is gear, one of `PackDefs::slot_ids`.
    pub slot_id: Option<String>,
    /// Prose about the item, empty when the pack gives none.
    pub examine: String,
}
