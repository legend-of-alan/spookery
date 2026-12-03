//! Steps that copy the docks pack, edit the copy, and read what the pack and its save hold.

use std::fs;
use std::path::Path;

use cucumber::{given, then};
use spookery_engine::testing::{read_position_text, replay_world};
use spookery_engine::{component, ecs, entity, Save};

use super::host;
use crate::support::{self, copy_pack, edit_save};
use crate::World;

/// The world time, in ticks, of an evening at the docks.
pub(crate) const EVENING_TICKS: u64 = 1290;

/// Rowan holds brass_key, and the stair door is open, as a round that ended with him in the
/// shop would have left it.
pub(crate) fn give_key_and_open_stairs(writer: &mut ecs::Writer<'_, Save>) {
    writer
        .get_mut::<component::Item>(&entity::Id::Actor("rowan".into()))
        .shift("brass_key", 1, None)
        .unwrap();
    (writer.get_mut::<component::Flag>(&entity::Id::Path("stairs".into())))
        .set("open", true)
        .unwrap();
}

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

/// Put `actor_id` on path `path_id`, walking it from `from_place_id` until tick `until_ticks`.
pub(crate) fn start_walk(
    defs: &spookery_engine::testing::PackDefs,
    writer: &mut ecs::Writer<'_, Save>,
    actor_id: &str,
    until_ticks: u64,
    from_place_id: &str,
    path_id: &str,
) {
    let path_def = defs.paths.get(&path_id.into());
    let exit = path_def.and_then(|path_def| path_def.get_exit_from(from_place_id));
    let exit = exit.unwrap_or_else(|| panic!("path {path_id} does not leave {from_place_id}"));
    let walk_action = spookery_engine::testing::PendingAction {
        verb: "travel".to_string(),
        source: spookery_engine::Source::Player,
        target: spookery_engine::Target::Path(path_id.into()),
        rule: "verb:travel".to_string(),
    };
    let actor_id = entity::Id::Actor(actor_id.into());
    writer
        .get_mut::<component::Position>(&actor_id)
        .set(exit.build_walker_position())
        .unwrap();
    writer
        .get_mut::<component::Act>(&actor_id)
        .set_busy(until_ticks, Some(walk_action))
        .unwrap();
}

/// The flags `actor_id` holds, in id order.
pub(crate) fn read_flags(world: &ecs::World<Save>, actor_id: &str) -> Vec<String> {
    let entity_id = entity::Id::Actor(actor_id.into());
    let flags = world.reader().get::<component::Flag>(&entity_id);
    flags.iter().map(|(flag, ())| flag.to_string()).collect()
}

/// The id of the cast member or place in `defs` whose name is `text`; any other text, such as
/// an id or an exit address, as written.
pub(crate) fn resolve_id(defs: &spookery_engine::testing::PackDefs, text: &str) -> String {
    let cast = defs.cast.keys().map(spookery_engine::ActorId::as_str);
    let mut ids = cast.chain(defs.places.keys().map(spookery_engine::PlaceId::as_str));
    let named = ids.find(|id| defs.get_name(id) == Some(text));
    named.unwrap_or(text).to_string()
}

#[given(expr = "a docks table")]
pub(crate) fn a_docks_table(world: &mut World) {
    let pack = copy_pack("docks", "status");
    world.pack_files_before = host::read_files(&pack);
    world.pack = Some(pack);
}

#[given(expr = "a docks table with a seated GM")]
async fn a_docks_table_with_a_seated_gm(world: &mut World) {
    let pack = copy_pack("docks", "gm-seat");
    let save_bytes = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    host::listen(world, &pack).await;
    host::seat_gm(world).await;
    host::find_live_mut(world).opened_save = save_bytes;
    world.pack = Some(pack);
}

#[given(expr = "a docks table with a seated player")]
async fn a_docks_table_with_a_seated_player(world: &mut World) {
    let pack = copy_pack("docks", "speech");
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "a docks table with a GM and a seated player")]
async fn a_docks_table_with_a_gm_and_a_seated_player(world: &mut World) {
    let pack = copy_pack("docks", "round");
    host::listen(world, &pack).await;
    host::seat_gm(world).await;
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
        let file_path = pack.join(file);
        let text = fs::read_to_string(&file_path).unwrap_or_else(|err| panic!("{file}: {err}"));
        assert!(text.contains(line), "{file} has no {line}");
        fs::write(&file_path, text.replace(line, "")).unwrap_or_else(|err| panic!("{file}: {err}"));
    }
    spookery_engine::testing::match_save_to_pack(&pack);
    world.pack = Some(pack);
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
        give_key_and_open_stairs(now);
        now.set_world_time(EVENING_TICKS);
    });
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[then(expr = "the pack bytes are unchanged")]
fn the_pack_bytes_are_unchanged(world: &mut World) {
    let pack = world.pack.as_ref().unwrap_or_else(|| panic!("no pack"));
    assert_eq!(
        host::read_files(pack),
        world.pack_files_before,
        "the command wrote the pack"
    );
}

#[then(expr = "round index is {int}")]
fn round_index_is(world: &mut World, round_index: u64) {
    assert_eq!(
        replay_world(host::find_pack(world)).round_index,
        round_index
    );
}

#[then(expr = "world_time is {int}")]
fn world_time_is(world: &mut World, world_time_ticks: u64) {
    assert_eq!(
        replay_world(host::find_pack(world)).world_time,
        world_time_ticks
    );
}

#[given(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<place>\S+|"[^"]+")$"#)]
#[then(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<place>\S+|"[^"]+")$"#)]
fn is_in(world: &mut World, actor: String, place: String) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let [actor_id, place_id] =
        [&actor, &place].map(|text| resolve_id(&defs, text.trim_matches('"')));
    assert_eq!(read_position_text(&now, &actor_id), place_id);
}

#[then(regex = r"^(?P<actor>\S+) (?P<has>has|does not have) flag (?P<flag>\S+)$")]
fn has_flag(world: &mut World, actor: String, has: String, flag: String) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let actor_id = resolve_id(&defs, &actor);
    let flags = read_flags(&now, &actor_id);
    assert_eq!(flags.contains(&flag), has == "has", "{actor_id}: {flags:?}");
}
