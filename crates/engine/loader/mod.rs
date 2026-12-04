//! Loading a pack: its files read, parsed, compiled and linted into `PackDefs`, and their hash.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::entity;
use crate::game::pack_defs::PackDefs;
use crate::hash::compute_blake2s_tagged;
use crate::Reason;

mod budget;
mod cast;
mod item;
pub(crate) mod lint;
mod map;
mod meters;
mod modifiers;
mod pack;
mod pack_files;
mod place;
mod refusal;
mod rule_list;
mod story;
mod verbs;
mod world;

use lint::entity_defs::{find_missing_components, find_unknown_meters, EntityDefs};
use lint::{
    find_unknown_ids_on_paths, find_unknown_modifiers, find_unknown_rule_items, start_fields,
};
use refusal::{Diagnostics, FileText, Locator};

/// Loads a pack and reports its diagnostics in load order: `pack.yaml`; the items and places under
/// `world/`, `world/map.yaml` and the optional `world/meters.yaml` and `world/world.yaml`;
/// `rules/meters.yaml`, then each cast and place file's own meters; the optional
/// `rules/modifiers.yaml`; a missing `rules/verbs.yaml` or `rules/budget.yaml`; verbs; `story/` and
/// each story's own meters; rule ids across files; the budget; lints across files, start fields
/// among them; and `checkpoint_every` and `commit_every`.
pub fn run(root: &Path) -> Result<PackDefs, Vec<Diagnostic>> {
    let mut diagnostics = Diagnostics::default();
    let mut places = BTreeMap::new();
    let mut cast = BTreeMap::new();
    let mut items = BTreeMap::new();
    let mut files_by_entity_id = BTreeMap::new();
    let mut place_meters = Vec::new();
    let mut unsorted_rules = Vec::new();
    let pack = diagnostics
        .keep(pack_files::read_text(root, "pack.yaml").and_then(|text| pack::load(&text)));
    for page in pack_files::collect_markdown(root, "world") {
        let Some(page) = diagnostics.keep(page) else {
            continue;
        };
        let rules = if page.file.starts_with("world/items/") {
            item::add(page, &mut items, &mut diagnostics)
        } else if page.file.starts_with("world/places/") {
            place::add(
                page,
                &mut places,
                &mut files_by_entity_id,
                &mut place_meters,
                &mut diagnostics,
            )
        } else {
            None
        };
        unsorted_rules.extend(rules.unwrap_or_default());
    }
    let path_defs =
        diagnostics.keep(pack_files::read_text(root, map::FILE).and_then(|text| map::load(&text)));
    let paths = (path_defs.as_ref())
        .and_then(|path_defs| diagnostics.keep(pack_defs::path::Paths::new(path_defs.clone())));
    let world_meters = if root.join("world/meters.yaml").is_file() {
        let file = "world/meters.yaml";
        diagnostics.keep(
            pack_files::read_text(root, file)
                .and_then(|text| meters::load(file, &text, Some(entity::Id::World))),
        )
    } else {
        Some(BTreeMap::new())
    };
    let world_and_note_indexes = if root.join(world::FILE).is_file() {
        diagnostics
            .keep(pack_files::read_text(root, world::FILE).and_then(|text| world::load(&text)))
    } else {
        Some((pack_defs::world::Def::default(), BTreeMap::new()))
    };
    let file = "rules/meters.yaml";
    let mut meters = diagnostics
        .keep(pack_files::read_text(root, file).and_then(|text| meters::load(file, &text, None)));
    for page in pack_files::collect_markdown(root, "cast") {
        let Some(page) = diagnostics.keep(page) else {
            continue;
        };
        let rules = cast::add(
            page,
            &mut cast,
            &mut files_by_entity_id,
            meters.as_mut(),
            &mut diagnostics,
        );
        unsorted_rules.extend(rules.unwrap_or_default());
    }
    for (file, own) in place_meters {
        if let Some(meters) = meters.as_mut() {
            meters::add_own(
                meters,
                own,
                None,
                &FileText::without_text(&file),
                &mut diagnostics,
            );
        }
    }
    let modifiers = match &meters {
        Some(meters) if root.join(modifiers::FILE).is_file() => diagnostics.keep(
            pack_files::read_text(root, modifiers::FILE)
                .and_then(|text| modifiers::load(&text, meters)),
        ),
        _ => Some(BTreeMap::new()),
    };
    let [verbs, budget] = ["rules/verbs.yaml", "rules/budget.yaml"].map(|file| {
        diagnostics
            .keep(pack_files::read_text(root, file))
            .map(|text| (file, text))
    });
    if let Some((file, text)) = &verbs {
        unsorted_rules.extend(
            diagnostics
                .keep(verbs::load(file, text))
                .unwrap_or_default(),
        );
    }
    let (story_rules, stories) = story::load_dir(
        root,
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
    let budget = budget.and_then(|(file, text)| diagnostics.keep(budget::load(file, &text)));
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
        Some(budget),
        Some(checkpoint_every),
        Some(commit_every),
    ) = (
        pack,
        world_and_note_indexes,
        paths,
        meters,
        world_meters,
        modifiers,
        budget,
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
        budget,
        checkpoint_every,
        commit_every,
        gm_notes: pack.gm_notes,
    })
}

/// The pack's `pack_rev`: a hash of `pack.yaml` and every file under `world/`, `cast/`, `rules/`
/// and `story/`. Any edit to a file that `run` reads moves it.
pub fn hash(root: &Path) -> Result<String, Reason> {
    let mut files = Vec::new();
    for entry_path in ["pack.yaml", "world", "cast", "rules", "story"] {
        pack_files::collect(&root.join(entry_path), root, &mut files)?;
    }
    files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut preimage = Vec::new();
    for (file, bytes) in files {
        preimage.extend(file.as_bytes());
        preimage.push(0);
        preimage.extend((bytes.len() as u64).to_be_bytes());
        preimage.extend(bytes);
    }
    Ok(compute_blake2s_tagged(&preimage))
}
