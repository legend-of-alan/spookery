//! The read-only check of a whole pack that `spook check` runs.

use std::path::Path;
use std::sync::Arc;

use crate::diagnostic::Diagnostic;
use crate::ecs;
use crate::loader;
use crate::store::journal;
use crate::store::save;
use crate::Reason;

/// Read the pack and report every loader and lint diagnostic. Writes nothing.
pub fn run(root: &Path) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let defs = match loader::load(root) {
        Ok(defs) => Some(Arc::new(defs)),
        Err(more) => {
            diagnostics.extend(more);
            None
        }
    };
    let mut save = None;
    match journal::read_save(&root.join(save::FILE)) {
        Ok(bytes) => match save::load(root, defs.as_ref(), &bytes) {
            Ok(loaded) => save = Some(loaded),
            Err(more) => diagnostics.extend(more),
        },
        Err(Reason::NotInSpec) => {}
        Err(reason) => diagnostics.push(
            Diagnostic::error(
                "state/save.yaml",
                reason,
                "state/save.yaml could not be read",
                "check that the file is readable",
            )
            .at_key_path("schema"),
        ),
    }
    if let Some(defs) = &defs {
        let world = save.map(|save| ecs::World::new(save, Arc::clone(defs)));
        let saved_flags = world
            .as_ref()
            .map(save::find_saved_flags)
            .unwrap_or_default();
        diagnostics.extend(loader::lint::run(defs, &saved_flags));
    }
    diagnostics
}
