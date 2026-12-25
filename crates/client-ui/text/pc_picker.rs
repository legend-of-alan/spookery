//! The PC picker: the PCs a login lists, as rows, and the picker as the plain surface prints it.

use std::collections::BTreeMap;

/// The PC picker's heading.
pub(crate) const HEADING: &str = "Choose a character";

/// The line under the picker when every PC is held.
pub(crate) const NONE_OPEN: &str = "None is free.";

/// One PC of the PC picker: its name as the login gives it, and its id while nobody holds it.
pub(crate) struct Row {
    pub(crate) name: String,
    pub(crate) open_id: Option<String>,
}

impl Row {
    /// `Rowan`, or `Rowan (in use)` for a PC someone holds.
    pub(crate) fn render_label(&self) -> String {
        match self.open_id {
            Some(_) => self.name.clone(),
            None => format!("{} (in use)", self.name),
        }
    }
}

/// Every PC a login lists, open and taken, sorted by label.
pub(crate) fn build_rows(
    open: &[String],
    taken: &[String],
    pc_names: &BTreeMap<String, String>,
) -> Vec<Row> {
    let name = |id: &String| pc_names.get(id).cloned().unwrap_or_default();
    let open = open.iter().map(|id| Row {
        name: name(id),
        open_id: Some(id.clone()),
    });
    let taken = taken.iter().map(|id| Row {
        name: name(id),
        open_id: None,
    });
    let mut rows: Vec<Row> = open.chain(taken).collect();
    rows.sort_by_key(Row::render_label);
    rows
}

/// The PC picker as the plain surface prints it: the heading, each row, and `None is free.` when every
/// PC is held.
pub(crate) fn render(rows: &[Row]) -> String {
    let labels: Vec<String> = rows.iter().map(Row::render_label).collect();
    let mut text = format!("{HEADING}:\n{}", labels.join("\n"));
    if rows.iter().all(|row| row.open_id.is_none()) {
        text.push('\n');
        text.push_str(NONE_OPEN);
    }
    text
}
