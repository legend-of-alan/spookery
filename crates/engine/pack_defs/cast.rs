//! What the pack says about one cast member.

use serde::Deserialize;

pub struct Def {
    pub control_type: spookery_protocol::ControlType,
    /// The name a player reads, the id when the pack gives none.
    pub name: String,
    pub body: String,
    pub idle: Option<IdleProfile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdleProfile {
    pub eligible: bool,
}
