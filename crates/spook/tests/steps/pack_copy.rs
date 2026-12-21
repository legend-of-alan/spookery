//! Steps that copy the docks pack and edit the copy.

use std::fs;
use std::path::Path;

use cucumber::{given, then};
use spookery_engine::{component, entity};

use crate::support::{self, copy_pack, edit_save};
use crate::World;

/// Appends `yaml`, one or more verb rules, to the pack's `rules/verbs.yaml`.
pub(crate) fn add_verb(pack: &Path, yaml: &str) {
    let verbs_path = pack.join("rules/verbs.yaml");
    let mut text = fs::read_to_string(&verbs_path).unwrap();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(yaml);
    fs::write(verbs_path, text).unwrap();
}

/// Replaces the first `from` in the file at `file_path` with `to`. Panics if the file has no `from`.
pub(crate) fn replace_in_file(file_path: &Path, from: &str, to: &str) {
    let text = fs::read_to_string(file_path).unwrap();
    assert!(
        text.contains(from),
        "missing {from} in {}",
        file_path.display()
    );
    fs::write(file_path, text.replacen(from, to, 1)).unwrap();
}

/// Writes `text` to the pack file at `file`, making its folder when the pack has none.
pub(crate) fn write_file(pack: &Path, file: &str, text: &str) {
    let file_path = pack.join(file);
    fs::create_dir_all(file_path.parent().unwrap()).unwrap();
    fs::write(file_path, text).unwrap();
}

/// Writes `story/tide.yaml`: one rule, `mark`, that watches the world's tide turn, with
/// `fields` written after its `when`.
pub(crate) fn write_tide_story(pack: &Path, fields: &str) {
    let when = "when:\n      change:\n        flag: tide_turned\n        becomes: true";
    let text = format!("schema: story\nid: tide\nrules:\n  - id: mark\n    {when}\n{fields}");
    write_file(pack, "story/tide.yaml", &text);
}

/// A meters list entry for meter `id`, from 0 to 6 at base 0, with its `hidden` key when it
/// has one.
pub(crate) fn format_meter_entry(id: &str, hidden: Option<bool>) -> String {
    let hidden = hidden.map_or(String::new(), |hidden| format!("    hidden: {hidden}\n"));
    format!("  - id: {id}\n    min: 0\n    base_cap: 6\n    max: 6\n    base: 0\n{hidden}")
}

#[given(expr = "a docks session")]
pub(crate) fn a_docks_session(world: &mut World) {
    let pack = copy_pack("docks", "status");
    world.pack_files_before = support::read_files(&pack);
    world.pack = Some(pack);
}

#[given(expr = "a docks session with a shown and a hidden meter on the shop and on the world")]
fn a_docks_session_with_shop_and_world_meters(world: &mut World) {
    let pack = copy_pack("docks", "shown-meters");
    write_shop_and_world_meters(&pack);
    world.pack = Some(pack);
}

/// Shows the shop's `comfort` at 2 and a world meter `omen` at 1, and gives the shop `damp` and
/// the world `doom`, which stay hidden.
pub(crate) fn write_shop_and_world_meters(pack: &Path) {
    let build_meter_yaml = |id: &str, extra_line: &str| {
        format!("  - id: {id}\n    min: 0\n    base_cap: 5\n    max: 5\n    base: 1\n{extra_line}")
    };
    let shown_line = "    hidden: false\n";
    let world_meters_yaml = [
        build_meter_yaml("omen", shown_line),
        build_meter_yaml("doom", ""),
    ]
    .concat();
    let world_meters = format!("schema: meters\nmeters:\n{world_meters_yaml}");
    fs::write(pack.join("world/meters.yaml"), world_meters).unwrap();
    let shop_page_path = pack.join("world/places/docks_shop.md");
    let shop_page = fs::read_to_string(&shop_page_path).unwrap();
    let max_line = "    max: 3\n";
    assert!(shop_page.contains(max_line), "{shop_page}");
    let shop_meters_yaml = format!("{max_line}{shown_line}{}", build_meter_yaml("damp", ""));
    fs::write(
        shop_page_path,
        shop_page.replace(max_line, &shop_meters_yaml),
    )
    .unwrap();
    support::match_save_to_pack(pack);
}

#[given(
    expr = "a docks session where the shop's gm_notes are {string} and the street's run to {int} characters"
)]
fn a_docks_session_with_shop_and_street_gm_notes(world: &mut World, notes: String, chars: usize) {
    let pack = copy_pack("docks", "gm-notes");
    add_place_gm_notes(&pack, "docks_shop", &notes);
    add_place_gm_notes(&pack, "docks_street", &"n".repeat(chars));
    support::match_save_to_pack(&pack);
    world.pack = Some(pack);
}

/// Gives the place `place_id` the `gm_notes` `notes` in its frontmatter.
pub(crate) fn add_place_gm_notes(pack: &Path, place_id: &str, notes: &str) {
    let place_page_path = pack.join(format!("world/places/{place_id}.md"));
    let frontmatter_end = "\n---\n";
    let notes_and_end = format!("\ngm_notes: {notes}{frontmatter_end}");
    replace_in_file(&place_page_path, frontmatter_end, &notes_and_end);
}

#[given(expr = "a docks session where Bram is called {string} and stands in the Gate Yard")]
fn a_docks_session_where_bram_is_called(world: &mut World, name: String) {
    let pack = copy_pack("docks", "bram-renamed");
    let bram = pack.join("cast/bram.md");
    let text = fs::read_to_string(&bram).unwrap_or_else(|err| panic!("bram: {err}"));
    let renamed = text.replace("name: Bram", &format!("name: {name}"));
    fs::write(&bram, renamed).unwrap_or_else(|err| panic!("bram: {err}"));
    edit_save(&pack, |now| {
        let bram = entity::Id::Actor("bram".into());
        now.get_mut::<component::Position>(&bram)
            .set("gate_yard")
            .unwrap();
    });
    world.pack = Some(pack);
}

#[given(expr = "a docks session where the shop, Aldric and the lamp oil have no name")]
fn a_docks_session_where_three_have_no_name(world: &mut World) {
    let pack = copy_pack("docks", "no-names");
    for (file, line) in [
        ("world/places/docks_shop.md", "name: Docks Shop\n"),
        ("cast/aldric.md", "name: Aldric\n"),
        ("world/items/lamp_oil.md", "name: Lamp oil\n"),
    ] {
        let file_path = pack.join(file);
        let text = fs::read_to_string(&file_path).unwrap_or_else(|err| panic!("{file}: {err}"));
        assert!(text.contains(line), "{file} has no {line}");
        fs::write(&file_path, text.replace(line, "")).unwrap_or_else(|err| panic!("{file}: {err}"));
    }
    spookery_engine::testing::match_save_to_pack(&pack);
    world.pack = Some(pack);
}

#[then(expr = "the pack bytes are unchanged")]
fn the_pack_bytes_are_unchanged(world: &mut World) {
    let pack = world.pack.as_ref().unwrap_or_else(|| panic!("no pack"));
    assert_eq!(
        support::read_files(pack),
        world.pack_files_before,
        "the command wrote the pack"
    );
}
