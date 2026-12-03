//! Steps that copy the docks pack, edit the copy, and check what a command left in it.

use std::fs;
use std::path::Path;

use cucumber::{given, then};
use spookery_engine::{component, ecs, entity, Save};

use super::host;
use crate::support::{self, copy_pack, edit_save};
use crate::World;

/// The world time, in ticks, of an evening at the docks.
pub(crate) const EVENING: u64 = 1290;

/// Rowan holds brass_key, and the stair door is open, as a round that ended with him in the
/// shop would have left it.
pub(crate) fn give_key(now: &mut ecs::Writer<'_, Save>) {
    now.get_mut::<component::Item>(&entity::Id::Actor("rowan".into()))
        .shift("brass_key", 1, None)
        .unwrap();
    (now.get_mut::<component::Flag>(&entity::Id::Path("stairs".into())))
        .set("open", true)
        .unwrap();
}

/// A trapdoor from the shop to a cellar, shown only to whoever carries `found_trapdoor`.
pub(crate) fn add_trapdoor(pack: &Path) {
    support::append(
        &pack.join("world/map.yaml"),
        "  - path: docks_shop -> cellar\n    id: trapdoor\n    revealed_by: found_trapdoor\n",
    );
    fs::write(
        pack.join("world/places/cellar.md"),
        "---\nschema: place\nid: cellar\nname: Cellar\n---\nUnder the shop.\n",
    )
    .unwrap();
}

/// Appends `yaml`, one or more verb rules, to the pack's `rules/verbs.yaml`.
pub(crate) fn add_verb(pack: &Path, yaml: &str) {
    let path = pack.join("rules/verbs.yaml");
    let mut text = fs::read_to_string(&path).unwrap();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(yaml);
    fs::write(path, text).unwrap();
}

/// Replaces the first `from` in the file at `path` with `to`. Panics if the file has no `from`.
pub(crate) fn replace_in_file(path: &Path, from: &str, to: &str) {
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains(from), "missing {from} in {}", path.display());
    fs::write(path, text.replacen(from, to, 1)).unwrap();
}

/// Writes `added` after `line` in the file at `path`.
pub(crate) fn add_after(path: &Path, line: &str, added: &str) {
    replace_in_file(path, line, &format!("{line}{added}"));
}

/// Writes `text` to the pack file at `file`, making its folder when the pack has none.
pub(crate) fn write_file(pack: &Path, file: &str, text: &str) {
    let path = pack.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Writes `story/tide.yaml`: one rule, `mark`, that watches the world's tide turn, with
/// `fields` written after its `when`.
pub(crate) fn write_tide_story(pack: &Path, fields: &str) {
    let when = "when:\n      change:\n        flag: tide_turned\n        becomes: true";
    let text = format!("schema: story\nid: tide\nrules:\n  - id: mark\n    {when}\n{fields}");
    write_file(pack, "story/tide.yaml", &text);
}

/// A meters list row for meter `id`, from 0 to 6 at base 0, with its `hidden` key when it
/// has one.
pub(crate) fn format_meter_row(id: &str, hidden: Option<bool>) -> String {
    let hidden = hidden.map_or(String::new(), |hidden| format!("    hidden: {hidden}\n"));
    format!("  - id: {id}\n    min: 0\n    base_cap: 6\n    max: 6\n    base: 0\n{hidden}")
}

/// Put `actor_id` on path `path_id`, walking it from `from_place_id` until tick `until_ticks`.
pub(crate) fn set_busy(
    defs: &spookery_engine::testing::PackDefs,
    now: &mut ecs::Writer<'_, Save>,
    actor_id: &str,
    until_ticks: u64,
    from_place_id: &str,
    path_id: &str,
) {
    let path_def = defs.paths.get(&path_id.into());
    let exit = path_def.and_then(|path_def| path_def.get_exit_from(from_place_id));
    let exit = exit.unwrap_or_else(|| panic!("path {path_id} does not leave {from_place_id}"));
    let actor_id = entity::Id::Actor(actor_id.into());
    now.get_mut::<component::Position>(&actor_id)
        .set(exit.build_walker_position())
        .unwrap();
    now.get_mut::<component::Act>(&actor_id)
        .set_busy(until_ticks, Some(walk_action(path_id)))
        .unwrap();
}

/// A walk along path `path_id` by the travel verb.
pub(crate) fn walk_action(path_id: &str) -> spookery_engine::testing::PendingAction {
    spookery_engine::testing::PendingAction {
        verb: "travel".to_string(),
        source: spookery_engine::Source::Player,
        target: spookery_engine::Target::Path(path_id.into()),
        rule: "verb:travel".to_string(),
    }
}

#[given(expr = "a docks table")]
pub(crate) fn a_docks_table(world: &mut World) {
    let pack = copy_pack("docks", "status");
    world.before = host::read_files(&pack);
    world.pack = Some(pack);
}

#[given(expr = "a docks table with a seated GM")]
async fn a_docks_table_with_a_seated_gm(world: &mut World) {
    let pack = copy_pack("docks", "gm-seat");
    let opened = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    host::listen(world, &pack).await;
    host::seat_gm(world).await;
    host::find_live_mut(world).opened_save = opened;
    world.pack = Some(pack);
}

#[given(expr = "a docks table with a seated player")]
async fn a_docks_table_with_a_seated_player(world: &mut World) {
    let pack = copy_pack("docks", "speech");
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "a docks table where Bram is called {string} and stands in the Gate Yard")]
fn a_docks_table_where_bram_is_called(world: &mut World, name: String) {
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

#[given(expr = "a docks table where the shop, Aldric and the lamp oil have no name")]
fn a_docks_table_where_three_have_no_name(world: &mut World) {
    let pack = copy_pack("docks", "no-names");
    for (file, line) in [
        ("world/places/docks_shop.md", "name: Docks Shop\n"),
        ("cast/aldric.md", "name: Aldric\n"),
        ("world/items/lamp_oil.md", "name: Lamp oil\n"),
    ] {
        let path = pack.join(file);
        let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("{file}: {err}"));
        assert!(text.contains(line), "{file} has no {line}");
        fs::write(&path, text.replace(line, "")).unwrap_or_else(|err| panic!("{file}: {err}"));
    }
    spookery_engine::testing::match_save_to_pack(&pack);
    world.pack = Some(pack);
}

#[given(expr = "the trapdoor is hidden and rowan does not carry found_trapdoor")]
async fn the_trapdoor_is_hidden(world: &mut World) {
    let pack = copy_pack("docks", "trapdoor");
    add_trapdoor(&pack);
    edit_save(&pack, |_| {});
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
    world.player_added = host::read_player_text(world);
}

#[given(expr = "the stairs exit costs 10 ticks")]
async fn the_stairs_cost_ten_ticks(world: &mut World) {
    let pack = copy_pack("docks", "ten-ticks");
    replace_in_file(
        &pack.join("world/map.yaml"),
        "      ticks: 2\n",
        "      ticks: 10\n",
    );
    edit_save(&pack, |now| {
        give_key(now);
        now.set_world_time(EVENING);
    });
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[then(expr = "the pack bytes are unchanged")]
fn the_pack_bytes_are_unchanged(world: &mut World) {
    let pack = world
        .pack
        .as_ref()
        .unwrap_or_else(|| panic!("no docks table"));
    assert_eq!(
        host::read_files(pack),
        world.before,
        "the command wrote the pack"
    );
}

#[then(expr = "save.yaml is unchanged since the seat")]
fn save_is_unchanged_since_the_seat(world: &mut World) {
    let seated = host::find_live_mut(world).seated_save.clone();
    let now = fs::read(host::find_pack(world).join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    assert_eq!(now, seated);
}
