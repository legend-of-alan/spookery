//! The read-only check of a whole pack that `spook check` runs.

use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::ecs;
use crate::format::save;
use crate::loader;
use crate::store::save_file;

/// Read the pack and report every loader and lint diagnostic. Writes nothing.
pub fn run(root: &Path) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let defs = match loader::run(root) {
        Ok(defs) => Some(defs),
        Err(more) => {
            diagnostics.extend(more);
            None
        }
    };
    let mut save = None;
    match save_file::read(root) {
        Ok(Some(file)) => match save::check_file(file.save, &file.bytes, defs.as_ref(), file.facts)
        {
            Ok(loaded) => save = Some(loaded),
            Err(more) => diagnostics.extend(more),
        },
        Ok(None) => {}
        Err(more) => diagnostics.extend(more),
    }
    if let Some(defs) = &defs {
        let world = save.map(ecs::World::new);
        let saved_flag_ids = world
            .as_ref()
            .map(save::list_saved_flag_ids)
            .unwrap_or_default();
        diagnostics.extend(loader::lint::run(defs, &saved_flag_ids));
    }
    diagnostics
}
