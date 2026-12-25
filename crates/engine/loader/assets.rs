//! A pack's assets: each place's scene, and the sprites `assets/manifest.yaml` declares. The host
//! bundles them for clients, and no round, save, journal or replay reads one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::diagnostic::{parse_tagged, Diagnostic};
use crate::game::pack_defs::PackDefs;
use crate::loader::lint;
use crate::loader::pack_files::Reader;
use crate::loader::refusal::Diagnostics;

pub(super) const FILE: &str = "assets/manifest.yaml";
const SCHEMA: &str = "assets";

/// Every asset a pack declares. Each file is a path from the pack root joined by `/`.
#[derive(Default, Serialize)]
pub struct Assets {
    /// Each place's glTF scene, by place id.
    #[serde(rename = "scenes")]
    pub(crate) scene_paths: BTreeMap<String, String>,
    /// By actor id.
    pub(crate) actors: BTreeMap<String, ActorGraphics>,
    /// The sprite sheet each item is drawn with over its actor, by item id.
    pub(crate) equipment: BTreeMap<String, SpriteSheet>,
}

impl Assets {
    /// Every file the assets name, each once, in path order.
    pub fn list_files(&self) -> BTreeSet<&str> {
        let sprite_sheets = self.actors.values().map(|actor| &actor.sprite_sheet);
        let sprite_sheet_paths = sprite_sheets
            .chain(self.equipment.values())
            .map(|sprite_sheet| &sprite_sheet.file);
        let portrait_paths = self
            .actors
            .values()
            .filter_map(|actor| actor.portrait_path.as_ref());
        (self.scene_paths.values())
            .chain(sprite_sheet_paths)
            .chain(portrait_paths)
            .map(String::as_str)
            .collect()
    }
}

/// What a client draws one actor with.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActorGraphics {
    pub(crate) sprite_sheet: SpriteSheet,
    #[serde(rename = "portrait", skip_serializing_if = "Option::is_none")]
    pub(crate) portrait_path: Option<String>,
}

/// A PNG with one row for each direction, and in each row the frames of `idle`, `walk`,
/// `attack`, `hit` and `ko` in that order.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteSheet {
    pub(crate) file: String,
    /// 5 for S, SE, E, NE and N, which a client mirrors for SW, W and NW, or 8 for S, SE, E, NE, N,
    /// NW, W and SW.
    pub(crate) directions: u32,
    pub(crate) animations: BTreeMap<String, AnimationSpec>,
}

/// How one animation of a sprite sheet plays.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AnimationSpec {
    pub(crate) frame_count: u32,
    /// Frames shown in a second.
    pub(crate) fps: u32,
}

/// The assets of the pack at `root`, whose defs are `defs`. Every actor has a sprite
/// sheet, and every file named is there, inside the pack, and its header reads as what it should
/// be.
pub fn load(root: &Path, defs: &PackDefs) -> Result<Assets, Vec<Diagnostic>> {
    let mut diagnostics = Diagnostics::default();
    diagnostics.extend(lint::assets::find_bad_scenes(root, defs));
    let text = Reader::Dir(root).read_text(FILE);
    let Some(mut assets) = diagnostics.keep(text.and_then(|text| parse(&text))) else {
        return diagnostics.into_result(Assets::default());
    };
    assets.scene_paths = (defs.places.iter())
        .map(|(place_id, place)| (place_id.to_string(), place.scene.scene_path.clone()))
        .collect();
    diagnostics.extend(lint::assets::run(root, defs, &assets));
    diagnostics.into_result(assets)
}

/// The assets the manifest `text` names, with each file's path made one from the pack root.
fn parse(text: &str) -> Result<Assets, Vec<Diagnostic>> {
    let Yaml {
        _schema,
        mut actors,
        mut equipment,
    } = parse_tagged(FILE, text, SCHEMA, false)?;
    let add_dir = |file: &mut String| file.insert_str(0, "assets/");
    for actor in actors.values_mut() {
        add_dir(&mut actor.sprite_sheet.file);
        actor.portrait_path.as_mut().map(add_dir);
    }
    for sprite_sheet in equipment.values_mut() {
        add_dir(&mut sprite_sheet.file);
    }
    Ok(Assets {
        scene_paths: BTreeMap::new(),
        actors,
        equipment,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    #[serde(default)]
    actors: BTreeMap<String, ActorGraphics>,
    #[serde(default)]
    equipment: BTreeMap<String, SpriteSheet>,
}
