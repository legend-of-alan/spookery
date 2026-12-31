use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use spookery_engine::testing as support;
use spookery_engine::{component, entity, Presence};

use crate::{build_rowan_presence, World};

/// One round in which the GM has `actor_id` play `verb` at `target`, and nothing is refused.
pub(crate) fn commit_as(pack: &Path, actor_id: &str, verb: &str, target: Option<&str>) {
    let lock = spookery_engine::lock::take(pack).unwrap();
    let mut session =
        spookery_engine::startup::resume(pack, lock).unwrap_or_else(|err| panic!("open: {err}"));
    let intent = spookery_protocol::QueueArgs {
        id: Some(format!("{actor_id}-{}", session.world().round_index + 1)),
        round_index: None,
        actor_id: Some(actor_id.to_string()),
        verb_id: Some(verb.to_string()),
        target: target.map(str::to_string),
        message_to: None,
        hold_ticks: None,
        rationale_code: "test".to_string(),
    };
    session
        .queue_gm_intent(&spookery_engine::Presence::default(), intent, || {
            panic!("the GM chose the id")
        })
        .unwrap_or_else(|code| panic!("queue: {code}"));
    let output = session
        .commit_round(&build_rowan_presence())
        .unwrap_or_else(|err| panic!("commit: {err}"));
    assert_eq!(support::list_refusals(&output.reports), "");
}

/// Mira keeps no habits.
pub(crate) fn stop_miras_habits(pack: &Path) {
    let path = pack.join("cast/mira.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let next = text.replace("  eligible: true\n", "  eligible: false\n");
    fs::write(&path, next).unwrap();
}

/// The ids of the exits Mira's map lists for the Docks Shop.
fn list_shop_exits_mira_knows(pack: &Path) -> Vec<String> {
    let session = spookery_engine::peek(pack).unwrap();
    let areas = session
        .build_map(&Presence::default(), &"mira".into())
        .unwrap();
    let shop = areas
        .iter()
        .find(|area| area.name == "Docks Shop")
        .unwrap_or_else(|| panic!("no shop on the map: {areas:?}"));
    shop.exits.iter().map(|exit| exit.id.clone()).collect()
}

/// The trapdoor under the shop's rug, and a `dig` verb on the shop and the street that sets
/// `found_trapdoor` on whoever digs. Mira starts in the shop and keeps no habits.
#[given(expr = "the shop has an exit revealed by the found_trapdoor flag")]
fn the_shop_has_a_trapdoor(world: &mut World) {
    let pack = support::copy_pack("docks", "map-last-seen");
    support::add_exit(
        &pack,
        "docks_shop",
        "cellar",
        "    id: trapdoor\n    revealed_by: found_trapdoor\n",
    );
    fs::write(
        pack.join("world/areas/cellar.yaml"),
        "schema: area\nid: cellar\nname: Cellar\nmesh: placeholder.glb\ngrid:\n  size: [5, 4]\ndescription: Under the shop.\n",
    )
    .unwrap();
    let dig = "  - id: dig
    when: { verb: dig }
    do:
      - flag: { of: self, id: found_trapdoor, value: true }";
    for area_id in ["docks_shop", "docks_street"] {
        super::rounds::add_area_rules(&pack, area_id, dig);
    }
    stop_miras_habits(&pack);
    support::edit_save(&pack, |ecs_world| {
        support::set_area(ecs_world, "mira", "docks_shop");
        support::set_position(ecs_world, "wren", [0, 0]);
    });
    world.pack = Some(pack);
}

#[given(expr = "Mira has visited the shop and left for the street")]
fn mira_has_visited_the_shop_and_left(world: &mut World) {
    commit_as(world.pack(), "mira", "wait", None);
    commit_as(
        world.pack(),
        "mira",
        "travel",
        Some("docks_shop.docks_street"),
    );
    let session = spookery_engine::peek(world.pack()).unwrap();
    assert_eq!(
        support::read_area_id(session.world(), "mira"),
        "docks_street"
    );
}

#[given(expr = "Mira is standing in the shop")]
fn mira_is_standing_in_the_shop(world: &mut World) {
    commit_as(world.pack(), "mira", "wait", None);
    assert!(!list_shop_exits_mira_knows(world.pack()).contains(&"trapdoor".to_string()));
}

#[when(expr = "Mira finds the trapdoor on the street")]
fn mira_finds_the_trapdoor_on_the_street(world: &mut World) {
    commit_as(world.pack(), "mira", "dig", None);
    let session = spookery_engine::peek(world.pack()).unwrap();
    let (ecs_world, mira) = (session.world(), entity::Id::Actor("mira".into()));
    assert_eq!(support::read_area_id(ecs_world, "mira"), "docks_street");
    let flags = ecs_world.reader().get::<component::Flag>(&mira);
    assert!(flags.contains("found_trapdoor"));
}

#[when(expr = "Mira finds the trapdoor")]
fn mira_finds_the_trapdoor(world: &mut World) {
    commit_as(world.pack(), "mira", "dig", None);
    let session = spookery_engine::peek(world.pack()).unwrap();
    assert_eq!(support::read_area_id(session.world(), "mira"), "docks_shop");
}

#[when(expr = "Mira travels back to the shop")]
fn mira_travels_back(world: &mut World) {
    commit_as(
        world.pack(),
        "mira",
        "travel",
        Some("docks_street.docks_shop"),
    );
    let session = spookery_engine::peek(world.pack()).unwrap();
    assert_eq!(support::read_area_id(session.world(), "mira"), "docks_shop");
}

#[then(expr = "Mira's map shows the shop without the trapdoor")]
fn miras_view_shows_no_trapdoor(world: &mut World) {
    let exits = list_shop_exits_mira_knows(world.pack());
    assert_eq!(exits, ["docks_shop.docks_street", "stairs"]);
}

#[then(expr = "Mira's map shows the shop with the trapdoor")]
fn miras_view_shows_the_trapdoor(world: &mut World) {
    let exits = list_shop_exits_mira_knows(world.pack());
    assert_eq!(exits, ["docks_shop.docks_street", "stairs", "trapdoor"]);
}

#[then(expr = "Mira's map shows the shop with the trapdoor after that round")]
fn miras_view_shows_the_trapdoor_after_that_round(world: &mut World) {
    miras_view_shows_the_trapdoor(world);
}
