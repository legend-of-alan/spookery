//! What the pack says about one item.

pub struct Def {
    /// The name a player reads, the id when the pack gives none.
    pub name: String,
    pub tags: Vec<String>,
    pub body: String,
}
