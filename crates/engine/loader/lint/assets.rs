//! Lints on a pack's assets: the ids the manifest names, its sheets, and the header of each file.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path};

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs::PackDefs;
use crate::loader::assets::{self, Manifest, Sheet};

/// The animations of every sheet.
const ANIMATION_IDS: [&str; 5] = ["idle", "walk", "attack", "hit", "ko"];

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Bytes read from the start of an asset. A PNG's size ends at byte 24, and a binary glTF header at
/// byte 12.
const HEADER_BYTES: u64 = 24;

/// Each unknown id, broken sheet and unusable file in `manifest`, the assets of the pack at `root`.
pub(in crate::loader) fn run(root: &Path, defs: &PackDefs, manifest: &Manifest) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for scene in defs
        .places
        .values()
        .filter_map(|place| place.scene.as_ref())
    {
        let checked = read_header(root, &scene.file).and_then(|header| header.check_glb());
        diagnostics.extend(checked.err().map(|problem| {
            Diagnostic::schema_error(&scene.place_file, &problem.message, problem.hint)
                .at_key_path("scene")
        }));
    }
    let mut refuse = |key_path: String, problem: Problem| {
        let diagnostic = Diagnostic::schema_error(assets::FILE, &problem.message, problem.hint);
        diagnostics.push(diagnostic.at_key_path(key_path));
    };
    for (actor_id, actor) in &manifest.actors {
        let key_path = format!("actors.{actor_id}");
        if !defs.cast.contains_key(actor_id.as_str()) {
            let message = format!("unknown actor '{actor_id}'");
            refuse(
                key_path.clone(),
                Problem::new(message, "name an actor from cast/"),
            );
        }
        for problem in list_sheet_problems(root, &actor.sheet) {
            refuse(format!("{key_path}.sheet"), problem);
        }
        if let Some(file) = &actor.portrait_file {
            let checked = read_header(root, file).and_then(|header| header.read_png_size());
            if let Err(problem) = checked {
                refuse(format!("{key_path}.portrait"), problem);
            }
        }
    }
    for (item_id, sheet) in &manifest.gear {
        let key_path = format!("gear.{item_id}");
        match defs.items.get(item_id) {
            None => refuse(
                key_path.clone(),
                Problem::new(
                    format!("unknown item '{item_id}'"),
                    "name an item from world/items/",
                ),
            ),
            Some(item) if item.slot_id.is_none() => refuse(
                key_path.clone(),
                Problem::new(
                    format!("item '{item_id}' names no slot, so it has no layer"),
                    "give the item a slot, or remove its layer",
                ),
            ),
            Some(_) => {}
        }
        for problem in list_sheet_problems(root, sheet) {
            refuse(key_path.clone(), problem);
        }
    }
    diagnostics
}

/// What is wrong with one asset, and how to fix it.
struct Problem {
    message: String,
    hint: &'static str,
}

impl Problem {
    fn new(message: String, hint: &'static str) -> Self {
        Self { message, hint }
    }
}

/// What is wrong with `sheet`. Its image is measured only against frames and directions that are
/// right.
fn list_sheet_problems(root: &Path, sheet: &Sheet) -> Vec<Problem> {
    let mut problems = Vec::new();
    let animations = &sheet.animations;
    let is_complete = animations.len() == ANIMATION_IDS.len()
        && ANIMATION_IDS.iter().all(|id| animations.contains_key(*id));
    if !is_complete {
        let ids: Vec<&str> = animations.keys().map(String::as_str).collect();
        problems.push(Problem::new(
            format!("the animations are [{}]", ids.join(", ")),
            "write exactly idle, walk, attack, hit and ko",
        ));
    }
    if animations.values().any(|it| it.frames == 0 || it.fps == 0) {
        problems.push(Problem::new(
            "an animation has 0 frames or 0 fps".to_string(),
            "give each animation 1 or more of both",
        ));
    }
    if ![5, 8].contains(&sheet.directions) {
        problems.push(Problem::new(
            format!("directions is {}", sheet.directions),
            "write 5 or 8",
        ));
    }
    let is_measurable = problems.is_empty();
    match read_header(root, &sheet.file).and_then(|header| header.read_png_size()) {
        Err(problem) => problems.push(problem),
        Ok((width, height)) if is_measurable => {
            let frames: u64 = animations.values().map(|it| u64::from(it.frames)).sum();
            let directions = sheet.directions;
            if u64::from(width) % frames != 0 || height % directions != 0 {
                problems.push(Problem::new(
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
    problems
}

/// The start of an asset file, at most `HEADER_BYTES` of it.
struct Header<'f> {
    file: &'f str,
    bytes: Vec<u8>,
    /// How long the whole file is.
    file_bytes: u64,
}

/// The header of the asset at `file`, a path from `root`, which must lead to a file inside it.
fn read_header<'f>(root: &Path, file: &'f str) -> Result<Header<'f>, Problem> {
    let outside = || {
        Problem::new(
            format!("the path '{file}' leaves the pack"),
            "write a path that stays inside the pack, with / and no ..",
        )
    };
    let is_plain = Path::new(file)
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    if !is_plain || file.contains('\\') {
        return Err(outside());
    }
    let missing = |_| {
        Problem::new(
            format!("{file} is missing"),
            "add the file, or fix its path",
        )
    };
    let asset_path = fs::canonicalize(root.join(file)).map_err(missing)?;
    if !asset_path.starts_with(fs::canonicalize(root).map_err(missing)?) {
        return Err(outside());
    }
    let mut bytes = Vec::new();
    let file_bytes = File::open(&asset_path)
        .and_then(|asset| {
            let file_bytes = asset.metadata()?.len();
            asset.take(HEADER_BYTES).read_to_end(&mut bytes)?;
            Ok(file_bytes)
        })
        .map_err(|_| Problem::new(format!("{file} could not be read"), "name a readable file"))?;
    Ok(Header {
        file,
        bytes,
        file_bytes,
    })
}

impl Header<'_> {
    /// Refuses a file that is not binary glTF 2.0 of the length its header gives.
    fn check_glb(&self) -> Result<(), Problem> {
        let read_u32 = |at: usize| {
            let bytes = self.bytes.get(at..at + 4)?;
            bytes.try_into().ok().map(u32::from_le_bytes)
        };
        let is_glb = self.bytes.starts_with(b"glTF")
            && read_u32(4) == Some(2)
            && read_u32(8).map(u64::from) == Some(self.file_bytes);
        is_glb.then_some(()).ok_or_else(|| {
            Problem::new(
                format!("{} is not a whole binary glTF 2.0 file", self.file),
                "export the scene as .glb",
            )
        })
    }

    /// The width and height of a PNG, each 1 or more.
    fn read_png_size(&self) -> Result<(u32, u32), Problem> {
        let read_u32 = |at: usize| {
            let bytes = self.bytes.get(at..at + 4)?;
            bytes.try_into().ok().map(u32::from_be_bytes)
        };
        let is_png =
            self.bytes.starts_with(PNG_SIGNATURE) && self.bytes.get(12..16) == Some(b"IHDR");
        (read_u32(16).zip(read_u32(20)))
            .filter(|(width, height)| is_png && *width > 0 && *height > 0)
            .ok_or_else(|| {
                Problem::new(
                    format!("{} is not a PNG", self.file),
                    "export the image as .png",
                )
            })
    }
}
