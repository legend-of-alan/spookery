//! Loading a pack: its files read, parsed, compiled and linted into `PackDefs`, and their hash.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::entity;
use crate::game::pack_defs::PackDefs;
use crate::hash::compute_blake2s_tagged;
use crate::Reason;

pub mod assets;
mod cast;
mod item;
pub(crate) mod lint;
mod map;
mod meters;
mod modifiers;
mod pack;
pub(crate) mod pack_files;
mod place;
mod refusal;
mod rule_list;
mod slots;
mod story;
mod verbs;
mod world;

use lint::entity_defs::{
    find_missing_components, find_unknown_entities, find_unknown_meters, EntityDefs,
};
use lint::{
    find_unknown_ids_on_paths, find_unknown_modifiers, find_unknown_rule_items, start_fields,
};
use refusal::{Diagnostics, FileText, Locator};

/// Loads a pack and reports its diagnostics in load order: `pack.yaml`; the optional
/// `world/slots.yaml`; the items and places under `world/`, `world/map.yaml` and the optional
/// `world/meters.yaml` and `world/world.yaml`; `rules/meters.yaml`, then each cast and place file's
/// own meters; the optional `rules/modifiers.yaml`; a missing `rules/verbs.yaml`; verbs; `story/`
/// and each story's own meters; rule ids across files; lints across files, start fields among them;
/// and `checkpoint_every` and `commit_every`.
pub fn run(root: &Path) -> Result<PackDefs, Vec<Diagnostic>> {
    run_with(&pack_files::Reader::Dir(root))
}

/// `run` for a pack held in memory as `files`, each as `pack_files::read_yaml_files` gives it. A
/// file is found only by its exact path, letter case included.
pub(crate) fn run_files(files: &[(String, Vec<u8>)]) -> Result<PackDefs, Vec<Diagnostic>> {
    run_with(&pack_files::Reader::Memory(files))
}

fn run_with(reader: &pack_files::Reader<'_>) -> Result<PackDefs, Vec<Diagnostic>> {
    let mut diagnostics = Diagnostics::default();
    let mut places = BTreeMap::new();
    let mut cast = BTreeMap::new();
    let mut items = BTreeMap::new();
    let mut files_by_entity_id = BTreeMap::new();
    let mut place_meters = Vec::new();
    let mut unsorted_rules = Vec::new();
    let pack = diagnostics.keep(
        reader
            .read_text("pack.yaml")
            .and_then(|text| pack::load(&text)),
    );
    let slot_ids = if reader.is_file(slots::FILE) {
        diagnostics.keep(
            reader
                .read_text(slots::FILE)
                .and_then(|text| slots::load(&text)),
        )
    } else {
        Some(Vec::new())
    };
    for yaml_file in reader.collect_yaml_files("world/items") {
        let Some((file, text)) = &diagnostics.keep(yaml_file) else {
            continue;
        };
        let rules = item::add(
            &FileText { file, text },
            slot_ids.as_deref(),
            &mut items,
            &mut diagnostics,
        );
        unsorted_rules.extend(rules.unwrap_or_default());
    }
    for yaml_file in reader.collect_yaml_files("world/places") {
        let Some((file, text)) = &diagnostics.keep(yaml_file) else {
            continue;
        };
        let rules = place::add(
            &FileText { file, text },
            &mut places,
            &mut files_by_entity_id,
            &mut place_meters,
            &mut diagnostics,
        );
        unsorted_rules.extend(rules.unwrap_or_default());
    }
    let path_defs = diagnostics.keep(
        reader
            .read_text(map::FILE)
            .and_then(|text| map::load(&text)),
    );
    let paths = (path_defs.as_ref())
        .and_then(|path_defs| diagnostics.keep(pack_defs::path::Paths::new(path_defs.clone())));
    let world_meters = if reader.is_file("world/meters.yaml") {
        let file = "world/meters.yaml";
        diagnostics.keep(
            reader
                .read_text(file)
                .and_then(|text| meters::load(file, &text, Some(entity::Id::World))),
        )
    } else {
        Some(BTreeMap::new())
    };
    let world_and_note_indexes = if reader.is_file(world::FILE) {
        diagnostics.keep(
            reader
                .read_text(world::FILE)
                .and_then(|text| world::load(&text)),
        )
    } else {
        Some((pack_defs::world::Def::default(), BTreeMap::new()))
    };
    let file = "rules/meters.yaml";
    let mut meters = diagnostics.keep(
        reader
            .read_text(file)
            .and_then(|text| meters::load(file, &text, None)),
    );
    for yaml_file in reader.collect_yaml_files("cast") {
        let Some((file, text)) = &diagnostics.keep(yaml_file) else {
            continue;
        };
        let rules = cast::add(
            &FileText { file, text },
            &mut cast,
            &mut files_by_entity_id,
            meters.as_mut(),
            &mut diagnostics,
        );
        unsorted_rules.extend(rules.unwrap_or_default());
    }
    for (file, own_meters) in place_meters {
        if let Some(meters) = meters.as_mut() {
            meters::add_own(
                meters,
                own_meters,
                None,
                &FileText::without_text(&file),
                &mut diagnostics,
            );
        }
    }
    let modifiers = match &meters {
        Some(meters) if reader.is_file(modifiers::FILE) => diagnostics.keep(
            reader
                .read_text(modifiers::FILE)
                .and_then(|text| modifiers::load(&text, meters)),
        ),
        _ => Some(BTreeMap::new()),
    };
    let file = "rules/verbs.yaml";
    if let Some(text) = diagnostics.keep(reader.read_text(file)) {
        unsorted_rules.extend(
            diagnostics
                .keep(verbs::load(file, &text))
                .unwrap_or_default(),
        );
    }
    let (story_rules, stories) = story::load(
        reader,
        &mut files_by_entity_id,
        meters.as_mut(),
        world_meters.as_ref(),
        &mut diagnostics,
    );
    unsorted_rules.extend(story_rules);
    let mut seen_ids = BTreeSet::new();
    for rule in &unsorted_rules {
        let duplicate_words = ("rule", "is already defined", "keep one rule with this id");
        let is_duplicate = !seen_ids.insert(rule.id.clone());
        let file_text = FileText::without_text(&rule.file);
        diagnostics.extend(
            is_duplicate.then(|| {
                file_text.refuse_duplicate(&rule.id, "", Locator::Nowhere, duplicate_words)
            }),
        );
    }
    let rules = pack_defs::rule::Rules::new(unsorted_rules);
    if let (Some(meters), Some(world_meters), Some(paths)) = (&meters, &world_meters, &paths) {
        let entity_defs = EntityDefs {
            meters,
            world_meters,
            cast: &cast,
            places: &places,
            paths,
            stories: &stories,
        };
        diagnostics.extend(find_unknown_meters(&entity_defs, &rules));
        diagnostics.extend(find_unknown_entities(&entity_defs, &rules));
        diagnostics.extend(find_missing_components(&entity_defs, &rules));
        if let Some((world, note_indexes_by_id)) = &world_and_note_indexes {
            diagnostics.extend(start_fields::run(
                &entity_defs,
                &items,
                world,
                &files_by_entity_id,
                note_indexes_by_id,
            ));
        }
    }
    if let Some(modifiers) = &modifiers {
        diagnostics.extend(find_unknown_modifiers(&rules, modifiers));
    }
    diagnostics.extend(find_unknown_rule_items(&rules, &items));
    if let Some(path_defs) = &path_defs {
        diagnostics.extend(find_unknown_ids_on_paths(path_defs, &places, &items));
    }
    let checkpoint_every = pack
        .as_ref()
        .and_then(|pack| diagnostics.keep(pack.read_checkpoint_every()));
    let commit_every = pack
        .as_ref()
        .and_then(|pack| diagnostics.keep(pack.read_commit_every()));
    diagnostics.into_result(())?;
    let (
        Some(pack),
        Some((world, _)),
        Some(paths),
        Some(meters),
        Some(world_meters),
        Some(modifiers),
        Some(slot_ids),
        Some(checkpoint_every),
        Some(commit_every),
    ) = (
        pack,
        world_and_note_indexes,
        paths,
        meters,
        world_meters,
        modifiers,
        slot_ids,
        checkpoint_every,
        commit_every,
    )
    else {
        unreachable!("a part that did not load reported why");
    };
    Ok(PackDefs {
        world,
        places,
        paths,
        cast,
        stories,
        rules,
        meters,
        world_meters,
        modifiers,
        items,
        slot_ids,
        checkpoint_every,
        commit_every,
        gm_brief: pack.gm_brief,
    })
}

/// The pack's `pack_rev`: a hash of the files `pack_files::read_yaml_files` reads. Any edit to
/// a file that `run` reads moves it.
pub fn hash(root: &Path) -> Result<String, Reason> {
    Ok(hash_files(&pack_files::read_yaml_files(root)?))
}

/// The `pack_rev` of a pack that holds `files`, sorted by path as
/// `pack_files::read_yaml_files` gives them.
pub(crate) fn hash_files(files: &[(String, Vec<u8>)]) -> String {
    let mut preimage = Vec::new();
    for (file, bytes) in files {
        preimage.extend(file.as_bytes());
        preimage.push(0);
        preimage.extend((bytes.len() as u64).to_be_bytes());
        preimage.extend(bytes);
    }
    compute_blake2s_tagged(&preimage)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{pack_files, run, run_files};
    use crate::testing::copy_pack;

    /// No scenario reaches this: the order files load in shows only in the diagnostics of a pack
    /// that does not load, and no command prints those for a stored pack version.
    #[test]
    fn a_broken_pack_reports_the_same_from_memory_as_from_its_directory() {
        let pack = copy_pack("docks", "load-from-memory");
        for dir in ["world/places/pier", "story/pier"] {
            fs::create_dir(pack.join(dir)).unwrap();
        }
        let story_yaml = "schema: story\nid: pier\nrules: []\n";
        for (file, bytes) in [
            ("world/places/pier.yaml", b"id: pier\n".as_slice()),
            ("world/places/pier/end.yaml", b"\xff"),
            ("story/pier.yaml", story_yaml.as_bytes()),
            ("story/pier/end.yaml", story_yaml.as_bytes()),
            ("story/tide.yaml", b"\xff"),
            ("rules/meters.yaml", b"\xff"),
        ] {
            fs::write(pack.join(file), bytes).unwrap();
        }
        fs::remove_file(pack.join("rules/verbs.yaml")).unwrap();
        let files = pack_files::read_yaml_files(&pack).unwrap();

        let from_dir = run(&pack).err().expect("the pack is broken");
        let from_memory = run_files(&files).err().expect("the pack is broken");

        assert_eq!(from_memory, from_dir);
        let reported_files: Vec<&str> = (from_memory.iter())
            .map(|diagnostic| diagnostic.file.as_str())
            .collect();
        assert_eq!(
            reported_files,
            [
                "world/places/pier/end.yaml",
                "world/places/pier.yaml",
                "rules/meters.yaml",
                "rules/verbs.yaml",
                "story/pier.yaml",
                "story/tide.yaml",
            ]
        );
    }
}
