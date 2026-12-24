//! Lints on a pack's assets: the ids the manifest names, its sheets, and the header of each file.

mod header;

use std::fs;
use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs::entity::ActorId;
use crate::game::pack_defs::PackDefs;
use crate::loader::assets::{self, Assets, Sheet};
use header::AssetError;
use spookery_protocol::ASSET_BUNDLE_CAP_BYTES;

/// The animations of every sheet.
const ANIMATION_IDS: [&str; 5] = ["idle", "walk", "attack", "hit", "ko"];

/// The most a pack's asset files hold together. The bundle keeps 1 MiB for the index before them.
const FILES_CAP_BYTES: u64 = ASSET_BUNDLE_CAP_BYTES - (1 << 20);

/// Each place whose scene is not a usable file of the pack at `root`.
pub(in crate::loader) fn find_bad_scenes(root: &Path, defs: &PackDefs) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for scene in defs.places.values().map(|place| &place.scene) {
        let checked = header::read(root, &scene.file).and_then(|header| header.check_glb());
        diagnostics.extend(checked.err().map(|error| {
            Diagnostic::schema_error(&scene.place_file, &error.message, error.hint)
                .at_key_path("scene")
        }));
    }
    diagnostics
}

/// Each actor without a sheet, unknown id, broken sheet and unusable image in `pack_assets`, the
/// assets of the pack at `root`, and files too large together for a client to fetch.
pub(in crate::loader) fn run(
    root: &Path,
    defs: &PackDefs,
    pack_assets: &Assets,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut refuse = |key_path: String, error: AssetError| {
        let diagnostic = Diagnostic::schema_error(assets::FILE, &error.message, error.hint);
        diagnostics.push(diagnostic.at_key_path(key_path));
    };
    for actor_id in defs.cast.keys().map(ActorId::as_str) {
        if !pack_assets.actors.contains_key(actor_id) {
            let message = format!("actor '{actor_id}' has no sprite sheet");
            let error = AssetError::new(message, "add the actor and its sheet");
            refuse(format!("actors.{actor_id}"), error);
        }
    }
    for (actor_id, actor) in &pack_assets.actors {
        let key_path = format!("actors.{actor_id}");
        if !defs.cast.contains_key(actor_id.as_str()) {
            let message = format!("unknown actor '{actor_id}'");
            refuse(
                key_path.clone(),
                AssetError::new(message, "name an actor from cast/"),
            );
        }
        for error in list_sheet_errors(root, &actor.sheet) {
            refuse(format!("{key_path}.sheet"), error);
        }
        if let Some(file) = &actor.portrait_file {
            let checked = header::read(root, file).and_then(|header| header.read_png_size());
            if let Err(error) = checked {
                refuse(format!("{key_path}.portrait"), error);
            }
        }
    }
    for (item_id, sheet) in &pack_assets.gear {
        let key_path = format!("gear.{item_id}");
        match defs.items.get(item_id) {
            None => refuse(
                key_path.clone(),
                AssetError::new(
                    format!("unknown item '{item_id}'"),
                    "name an item from world/items/",
                ),
            ),
            Some(item) if item.slot_id.is_none() => refuse(
                key_path.clone(),
                AssetError::new(
                    format!("item '{item_id}' names no slot, so it has no layer"),
                    "give the item a slot, or remove its layer",
                ),
            ),
            Some(_) => {}
        }
        for error in list_sheet_errors(root, sheet) {
            refuse(key_path.clone(), error);
        }
    }
    let total_bytes: u64 = (pack_assets.list_files().into_iter())
        .filter_map(|file| Some(fs::metadata(root.join(file)).ok()?.len()))
        .sum();
    if total_bytes > FILES_CAP_BYTES {
        let message =
            format!("the assets are {total_bytes} bytes together, over {FILES_CAP_BYTES}");
        let hint = "make the files smaller, or name fewer";
        diagnostics.push(Diagnostic::schema_error(assets::FILE, &message, hint));
    }
    diagnostics
}

/// What is wrong with `sheet`. Its image is measured only against frames and directions that are
/// right.
fn list_sheet_errors(root: &Path, sheet: &Sheet) -> Vec<AssetError> {
    let mut errors = Vec::new();
    let animations = &sheet.animations;
    let is_complete = animations.len() == ANIMATION_IDS.len()
        && ANIMATION_IDS.iter().all(|id| animations.contains_key(*id));
    if !is_complete {
        let animation_ids: Vec<&str> = animations.keys().map(String::as_str).collect();
        errors.push(AssetError::new(
            format!("the animations are [{}]", animation_ids.join(", ")),
            "write exactly idle, walk, attack, hit and ko",
        ));
    }
    if animations.values().any(|it| it.frames == 0 || it.fps == 0) {
        errors.push(AssetError::new(
            "an animation has 0 frames or 0 fps".to_string(),
            "give each animation 1 or more of both",
        ));
    }
    if ![5, 8].contains(&sheet.directions) {
        errors.push(AssetError::new(
            format!("directions is {}", sheet.directions),
            "write 5 or 8",
        ));
    }
    let is_measurable = errors.is_empty();
    match header::read(root, &sheet.file).and_then(|header| header.read_png_size()) {
        Err(error) => errors.push(error),
        Ok((width, height)) if is_measurable => {
            let frames: u64 = animations.values().map(|it| u64::from(it.frames)).sum();
            let directions = sheet.directions;
            if u64::from(width) % frames != 0 || height % directions != 0 {
                errors.push(AssetError::new(
                    format!(
                        "{} is {width}x{height}, which does not hold {frames} frames across and \
                         {directions} directions down",
                        sheet.file
                    ),
                    "make every frame the same size, with no padding",
                ));
            }
        }
        Ok(_) => {}
    }
    errors
}
