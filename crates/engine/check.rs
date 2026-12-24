//! The read-only check of a whole pack that `spook check` runs.

use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::game::ecs;
use crate::loader;
use crate::startup::save_file;
use crate::storage::save;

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
        Ok(Some(file)) => match save_file::check(file, defs.as_ref()) {
            Ok(loaded) => save = Some(loaded),
            Err(more) => diagnostics.extend(more),
        },
        Ok(None) => {}
        Err(more) => diagnostics.extend(more),
    }
    if let Some(defs) = &defs {
        diagnostics.extend(loader::assets::load(root, defs).err().unwrap_or_default());
        let world = save.map(ecs::World::new);
        let saved_flag_ids = world
            .as_ref()
            .map(save::list_saved_flag_ids)
            .unwrap_or_default();
        diagnostics.extend(loader::lint::run(defs, &saved_flag_ids));
    }
    diagnostics
}
