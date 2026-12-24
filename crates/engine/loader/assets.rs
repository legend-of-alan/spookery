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
pub struct Manifest {
    /// Each place's glTF scene, by place id.
    #[serde(rename = "scenes")]
    pub scene_files: BTreeMap<String, String>,
    /// By actor id.
    pub actors: BTreeMap<String, Actor>,
    /// The paper-doll layer of each gear, by item id.
    pub gear: BTreeMap<String, Sheet>,
}

impl Manifest {
    /// Every file the manifest names, each once, in path order.
    pub fn list_files(&self) -> BTreeSet<&str> {
        let sheets = self.actors.values().map(|actor| &actor.sheet);
        let sheet_files = sheets.chain(self.gear.values()).map(|sheet| &sheet.file);
        let portrait_files = self
            .actors
            .values()
            .filter_map(|a| a.portrait_file.as_ref());
        (self.scene_files.values())
            .chain(sheet_files)
            .chain(portrait_files)
            .map(String::as_str)
            .collect()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    pub sheet: Sheet,
    #[serde(rename = "portrait", skip_serializing_if = "Option::is_none")]
    pub portrait_file: Option<String>,
}

/// A PNG sprite sheet: one row for each direction, and in each row the frames of `idle`, `walk`,
/// `attack`, `hit` and `ko` in that order.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub file: String,
    /// 5 for S, SE, E, NE and N, which a client mirrors for SW, W and NW, or 8 for S, SE, E, NE, N,
    /// NW, W and SW.
    pub directions: u32,
    pub animations: BTreeMap<String, Animation>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    pub frames: u32,
    /// Frames shown in a second.
    pub fps: u32,
}

/// The assets of the pack at `root`, whose defs are `defs`, or `None` when it declares none. Every
/// file named is there, inside the pack, and its header reads as what it should be.
pub fn load(root: &Path, defs: &PackDefs) -> Result<Option<Manifest>, Vec<Diagnostic>> {
    let reader = Reader::Dir(root);
    let mut diagnostics = Diagnostics::default();
    let mut manifest = Manifest::default();
    if reader.is_file(FILE) {
        let yaml = reader.read_text(FILE).and_then(|text| parse(&text));
        manifest = diagnostics.keep(yaml).unwrap_or_default();
    }
    for (place_id, place) in &defs.places {
        if let Some(scene) = &place.scene {
            (manifest.scene_files).insert(place_id.to_string(), scene.file.clone());
        }
    }
    diagnostics.extend(lint::assets::run(root, defs, &manifest));
    let is_empty = manifest.list_files().is_empty();
    diagnostics.into_result((!is_empty).then_some(manifest))
}

/// The manifest `text` holds, with each file's path made one from the pack root.
fn parse(text: &str) -> Result<Manifest, Vec<Diagnostic>> {
    let Yaml {
        _schema,
        mut actors,
        mut gear,
    } = parse_tagged(FILE, text, SCHEMA, false)?;
    let add_dir = |file: &mut String| file.insert_str(0, "assets/");
    for actor in actors.values_mut() {
        add_dir(&mut actor.sheet.file);
        actor.portrait_file.as_mut().map(add_dir);
    }
    for sheet in gear.values_mut() {
        add_dir(&mut sheet.file);
    }
    Ok(Manifest {
        scene_files: BTreeMap::new(),
        actors,
        gear,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yaml {
    #[serde(rename = "schema")]
    _schema: String,
    #[serde(default)]
    actors: BTreeMap<String, Actor>,
    #[serde(default)]
    gear: BTreeMap<String, Sheet>,
}
