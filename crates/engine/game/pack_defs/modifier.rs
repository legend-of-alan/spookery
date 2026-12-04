//! One modifier: the meter it modifies and its cap.

pub struct Def {
    /// The actor meter it modifies.
    pub meter_id: String,
    /// The most stacks one actor holds, from any source. At least 1.
    pub max_stacks: usize,
    /// Kept off the players' views.
    pub hidden: bool,
}
