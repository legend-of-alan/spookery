//! `pack.yaml`: the pack's id, title, system and the GM's tone and flavor.

use serde::Deserialize;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::loader::refusal::{FileText, Locator};

const SCHEMA: &str = "pack";

pub(super) fn load(text: &str) -> Result<Yaml, Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged("pack.yaml", text, SCHEMA, false)?;
    let empty_words = ("id is empty", "set id to a short pack id");
    let diagnostic = FileText::without_text("pack.yaml").refuse_empty(
        &yaml.id,
        "id",
        Locator::Nowhere,
        empty_words,
    );
    diagnostic.map_or(Ok(yaml), |diagnostic| Err(vec![diagnostic]))
}

impl Yaml {
    /// Rounds between checkpoints: 100 when unset, refused when 0.
    pub(super) fn read_checkpoint_every(&self) -> Result<u64, Vec<Diagnostic>> {
        read_round_count("checkpoint_every", self.checkpoint_every, 100)
    }

    /// Rounds one journal line holds: 1 when unset, refused when 0.
    pub(super) fn read_commit_every(&self) -> Result<u64, Vec<Diagnostic>> {
        read_round_count("commit_every", self.commit_every, 1)
    }
}

/// The count of rounds `key` sets, `default` when it is unset. 0 is refused.
fn read_round_count(
    key: &str,
    round_count: Option<u64>,
    default: u64,
) -> Result<u64, Vec<Diagnostic>> {
    match round_count {
        None => Ok(default),
        Some(0) => Err(vec![Diagnostic::schema_error(
            "pack.yaml",
            &format!("{key} is 0"),
            &format!("set {key} to a positive number of rounds, or omit it"),
        )
        .at_key_path(key)]),
        Some(round_count) => Ok(round_count),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    id: String,
    #[serde(rename = "title")]
    _title: String,
    #[serde(rename = "system")]
    _system: String,
    checkpoint_every: Option<u64>,
    commit_every: Option<u64>,
    #[serde(default)]
    pub(super) gm_notes: String,
}
