//! Steps on tiles: where an actor stands, what lies there, and verbs that read or cross a grid.

use std::path::Path;

use cucumber::{given, then};
use spookery_engine::testing::replay_world;
use spookery_engine::{component, entity, Presence};

use super::host;
use super::pack_copy::replace_in_file;
use crate::support::{self, copy_pack, edit_save};
use crate::World;

fn find_or_copy_pack(world: &mut World) -> &Path {
    (world.pack).get_or_insert_with(|| copy_pack("docks", "tiles"))
}

/// `x,y` as a position.
fn parse_position(text: &str) -> [i32; 2] {
    let (x, y) = text.split_once(',').expect("x,y");
    [x.parse().unwrap(), y.parse().unwrap()]
}

/// `rotation` is empty where the step leaves it out, and the actor then faces the way they do.
#[given(regex = r"^(rowan|harbormouse) stands at (\d,\d) in (\w+?)(?:, facing (\w+))?$")]
fn stands_at(
    world: &mut World,
    actor_id: String,
    position: String,
    area_id: String,
    rotation: String,
) {
    edit_save(find_or_copy_pack(world), |now| {
        support::set_area(now, &actor_id, &area_id);
        support::set_position(now, &actor_id, parse_position(&position));
        if !rotation.is_empty() {
            let mut transform = support::read_transform(now, &actor_id);
            transform.rotation = serde_json::from_value(rotation.into()).unwrap();
            let entity_id = entity::Id::Actor(actor_id.as_str().into());
            let mut transform_mut = now.get_mut::<component::Transform>(&entity_id);
            transform_mut.set(transform).unwrap();
        }
    });
}

#[given(regex = r"^(rowan|harbormouse) is claimed and stands at (\d,\d) in (\w+)$")]
async fn is_claimed_and_stands_at(
    world: &mut World,
    actor_id: String,
    position: String,
    area_id: String,
) {
    stands_at(world, actor_id.clone(), position, area_id, String::new());
    let pack = host::find_pack(world).to_path_buf();
    host::serve_in_process(world, &pack).await;
    host::claim_actor(world, &pack, &actor_id).await;
}

#[then(regex = r"^(rowan|harbormouse) stands at (\d,\d) in (\w+), facing (\w+)$")]
fn stands_facing(
    world: &mut World,
    actor_id: String,
    position: String,
    area_id: String,
    rotation: String,
) {
    let now = replay_world(host::find_pack(world));
    let transform = support::read_transform(&now, &actor_id);
    let facing = serde_json::to_value(transform.rotation).unwrap();
    assert_eq!(
        (support::read_area_id(&now, &actor_id), transform.position),
        (area_id, parse_position(&position)),
        "{}",
        world.refusals
    );
    assert_eq!(facing, rotation.as_str());
}

#[given(expr = "the pack's max_climb is {int}")]
fn the_packs_max_climb_is(world: &mut World, max_climb: u16) {
    let path = find_or_copy_pack(world).join("world/world.yaml");
    support::append(&path, &format!("movement:\n  max_climb: {max_climb}\n"));
}

/// `to_rotation` is a rotation, or `unset` to leave it out.
#[given(regex = r"^the shop's exit to the street leads to (\d,\d) with to_rotation (\w+)$")]
fn the_street_exit_leads_to(world: &mut World, position: String, to_rotation: String) {
    let path = find_or_copy_pack(world).join("world/areas/docks_shop.yaml");
    let line = "    to_area: docks_street\n    to_tile: [2, 0]\n";
    let mut exit = format!("    to_area: docks_street\n    to_tile: [{position}]\n");
    if to_rotation != "unset" {
        exit.push_str(&format!("    to_rotation: {to_rotation}\n"));
    }
    replace_in_file(&path, line, &exit);
}

/// The wheel shed's `entry_tile` is `3,1`, the closet has one tile, where Lark stands, Wick stands
/// on `3,3` of the yard, and Hob on `0,0` of the hall, a row of three whose middle tile blocks.
#[given(expr = "the verb {string} of target {word} moves its actor by {string}")]
fn the_verb_moves_its_actor(world: &mut World, verb_id: String, target: String, fields: String) {
    let pack = find_or_copy_pack(world);
    let shed_path = pack.join("world/areas/wheel_shed.yaml");
    replace_in_file(&shed_path, "exits:\n", "entry_tile: [3, 1]\nexits:\n");
    let closet = "schema: area\nid: closet\nname: Closet\nmesh: placeholder.glb\ngrid:\n  size: [1, 1]\ndescription: A closet.\n";
    std::fs::write(pack.join("world/areas/closet.yaml"), closet).unwrap();
    let lark = "schema: cast\nid: lark\ncontrol_type: npc\narea: closet\nposition: [0, 0]\nname: Lark\nidle:\n  eligible: false\nexamine_text: Lark.\n";
    support::add_actor(pack, "lark", lark);
    let wick = lark
        .replace("id: lark", "id: wick")
        .replace("name: Lark", "name: Wick");
    let wick = wick
        .replace("area: closet", "area: gate_yard")
        .replace("[0, 0]", "[3, 3]");
    support::add_actor(pack, "wick", &wick);
    let hall = closet.replace("closet", "hall").replace("Closet", "Hall");
    let hall_grid =
        "[3, 1]\n  tiles:\n    - { rect: [[1, 0], [1, 0]], collision_layers: [movement] }";
    let hall = hall.replace("[1, 1]", hall_grid);
    std::fs::write(pack.join("world/areas/hall.yaml"), hall).unwrap();
    let hob = lark
        .replace("id: lark", "id: hob")
        .replace("name: Lark", "name: Hob");
    support::add_actor(pack, "hob", &hob.replace("area: closet", "area: hall"));
    let rule = format!("\n  - id: {verb_id}\n    when: {{ verb: {verb_id}, target: {target} }}\n    do:\n      - move: {{ {fields}, teleport: true }}\n");
    support::append(&pack.join("rules/verbs.yaml"), &rule);
}

/// A verb that sets its actor's flag `spotted` while `cond` holds. In the yard, tile `4,3` blocks
/// sight, `1,3` blocks projectiles, `1,4` is one high, `5,4` has the tag `shade` and Briar's `3,0` the tag
/// `ruts`.
#[given(expr = "the yard's verb {string} of target {word} asks {string}")]
fn the_yards_verb_asks(world: &mut World, verb_id: String, target: String, cond: String) {
    let pack = find_or_copy_pack(world);
    let tiles_yaml = "  tiles:\n    - { rect: [[4, 3], [4, 3]], collision_layers: [sight] }\n    - { rect: [[1, 3], [1, 3]], collision_layers: [projectiles] }\n    - { rect: [[1, 4], [1, 4]], elevation: 1 }\n    - { rect: [[5, 4], [5, 4]], tags: [shade] }\n    - { rect: [[3, 0], [3, 0]], tags: [ruts] }\n";
    let yard_path = pack.join("world/areas/gate_yard.yaml");
    replace_in_file(&yard_path, "  tiles:\n", tiles_yaml);
    let rule = format!("\n  - id: {verb_id}\n    when: {{ verb: {verb_id}, target: {target} }}\n    if:\n      - {{ {cond} }}\n    do:\n      - flag: {{ of: self, id: spotted, value: true }}\n");
    support::append(&pack.join("rules/verbs.yaml"), &rule);
}

#[then(regex = r"^harbormouse's spot (lands|is refused)$")]
fn harbormouses_spot_lands(world: &mut World, outcome: String) {
    let now = replay_world(host::find_pack(world));
    let spotted = support::read_flags(&now, "harbormouse").contains(&"spotted".to_string());
    assert_eq!(spotted, outcome == "lands", "{}", world.refusals);
    let is_ineligible = world.refusals.ends_with("INELIGIBLE");
    assert_eq!(is_ineligible, !spotted, "{}", world.refusals);
}

#[given(regex = r"^rowan carries lamp_oil and stands at (\d,\d) in docks_shop$")]
fn rowan_carries_oil(world: &mut World, position: String) {
    let pack = find_or_copy_pack(world);
    edit_save(pack, |now| support::give_item(now, "rowan", "lamp_oil"));
    stands_at(
        world,
        "rowan".into(),
        position,
        "docks_shop".into(),
        String::new(),
    );
}

#[given(expr = "rowan's docks session with lamp_oil in hand")]
fn rowans_session_with_oil(world: &mut World) {
    let pack = find_or_copy_pack(world);
    edit_save(pack, |now| support::give_item(now, "rowan", "lamp_oil"));
}

/// `tile_counts` lists each tile the item lies on as `x,y count`, joined by `, `.
#[then(expr = "rowan's view shows {word} at {string}")]
fn rowans_view_shows(world: &mut World, item_id: String, tile_counts: String) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let view = session.perceive(&Presence::default(), "rowan").unwrap();
    let seen = (view.items.iter()).filter(|stack| stack.id == item_id);
    let seen = seen.map(|stack| (stack.tile.expect("a floor tile"), stack.count));
    assert_eq!(render_tile_counts(seen), tile_counts);
}

#[then(regex = r#"^(\w+)'s floor has (\w+) at "(.*)"$"#)]
fn the_floor_has(world: &mut World, area_id: String, item_id: String, tile_counts: String) {
    let now = replay_world(host::find_pack(world));
    let entity_id = entity::Id::Area(area_id.as_str().into());
    let floor_items = now.reader().get::<component::FloorItem>(&entity_id);
    let matching_items = floor_items.iter().filter(|(_, id, _)| *id == item_id);
    let found = matching_items.map(|(position, _, count)| (position, count));
    assert_eq!(render_tile_counts(found), tile_counts);
}

fn render_tile_counts(tile_counts: impl Iterator<Item = ([i32; 2], u32)>) -> String {
    let mut tile_counts: Vec<_> = tile_counts.collect();
    tile_counts.sort_by_key(|([x, y], _)| (*y, *x));
    let texts = tile_counts.iter();
    let texts = texts.map(|([x, y], count)| format!("{x},{y} {count}"));
    texts.collect::<Vec<_>>().join(", ")
}

/// A story sets an actor's flag `ferried` when they land on tile `tile` of the street, `cobbled`
/// when they land on another of its tiles, and `departed` when they leave the shop.
#[given(
    regex = r"^a story flags who leaves the shop, and tells an arrival on (\d,\d) of the street from one on its other tiles$"
)]
fn a_story_reads_the_arrival_tile(world: &mut World, tile: String) {
    let pack = find_or_copy_pack(world);
    let street_path = pack.join("world/areas/docks_street.yaml");
    let size = "  size: [5, 4]\n";
    let tagged = format!("{size}  tiles:\n    - {{ rect: [[{tile}], [{tile}]], tags: [ferry] }}\n");
    replace_in_file(&street_path, size, &tagged);
    let build_rule = |flag_id: &str, watch: &str, cond: &str| {
        format!("  - id: {flag_id}\n    when: {{ change: {{ {watch} }} }}\n    if: [{cond}]\n    do: [{{ flag: {{ of: self, id: {flag_id}, value: true }} }}]\n")
    };
    let ferried = build_rule(
        "ferried",
        "arrive: docks_street",
        "{ tile_tag: { tag: ferry } }",
    );
    let cobbled = build_rule(
        "cobbled",
        "arrive: docks_street",
        "{ not: { tile_tag: { tag: ferry } } }",
    );
    let departed = build_rule("departed", "leave: docks_shop", "");
    let story = format!("schema: story\nid: landing\nrules:\n{ferried}{cobbled}{departed}");
    std::fs::write(pack.join("story/landing.yaml"), story).unwrap();
    support::match_save_to_pack(pack);
}

/// `flag_ids` is `none` or every flag rowan has, joined by `, `.
#[then(expr = "rowan's flags are {string}")]
fn rowans_flags_are(world: &mut World, flag_ids: String) {
    let now = replay_world(host::find_pack(world));
    let found = support::read_flags(&now, "rowan").join(", ");
    assert_eq!(found, flag_ids.replace("none", ""));
}
