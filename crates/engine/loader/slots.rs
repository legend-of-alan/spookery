//! `world/slots.yaml`: the slots gear is equipped in, in order.

use serde::Deserialize;
use serde_saphyr::Spanned;

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::loader::refusal::{build_file_location, Diagnostics, FileText, Locator};

pub(super) const FILE: &str = "world/slots.yaml";
const SCHEMA: &str = "slots";

/// The slot ids in file order. An empty id, or one listed twice, is refused.
pub(super) fn load(text: &str) -> Result<Vec<String>, Vec<Diagnostic>> {
    let yaml: Yaml = parse_tagged(FILE, text, SCHEMA, false)?;
    let file_text = FileText { file: FILE, text };
    let mut diagnostics = Diagnostics::default();
    let mut slot_ids: Vec<String> = Vec::new();
    for (index, slot_id) in yaml.slot_ids.into_iter().enumerate() {
        let key_path = format!("slots[{index}]");
        let at = Locator::FileLocation(build_file_location(&slot_id));
        let id = slot_id.value;
        let empty_words = ("a slot id is empty", "write a short slot id");
        let duplicate_words = ("slot", "is listed twice", "keep one slot with this id");
        let diagnostic = file_text
            .refuse_empty(&id, &key_path, at, empty_words)
            .or_else(|| {
                (slot_ids.contains(&id))
                    .then(|| file_text.refuse_duplicate(&id, &key_path, at, duplicate_words))
            });
        match diagnostic {
            Some(diagnostic) => diagnostics.push(diagnostic),
            None => slot_ids.push(id),
        }
    }
    diagnostics.into_result(slot_ids)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    #[serde(rename = "slots")]
    slot_ids: Vec<Spanned<String>>,
}
