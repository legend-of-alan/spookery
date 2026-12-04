use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use spookery_engine::testing as support;
use spookery_engine::{component, entity, Presence};

use super::pack_copy::read_files;
use crate::{build_rowan_presence, World};

/// One round in which the GM has Mira play `verb` at `target`.
fn play_as_mira(pack: &Path, verb: &str, target: Option<&str>) {
    let lock = spookery_engine::lock::take(pack).unwrap();
    let (mut session, _) =
        spookery_engine::startup::resume(pack, lock).unwrap_or_else(|err| panic!("open: {err}"));
    let intent = spookery_protocol::QueueArgs {
        id: Some(format!("mira-{}", session.world().round_index + 1)),
        round_index: None,
        actor_id: Some("mira".to_string()),
        verb_id: Some(verb.to_string()),
        target: target.map(str::to_string),
        message_to: None,
        rationale_code: "test".to_string(),
    };
    session
        .queue_gm_intent(&spookery_engine::Presence::default(), intent, || {
            panic!("the GM chose the id")
        })
        .unwrap_or_else(|code| panic!("queue: {code}"));
    let last_round_at = session.world().last_round_at.clone();
    session
        .play(&build_rowan_presence(), &last_round_at)
        .unwrap_or_else(|err| panic!("play: {err}"));
}

/// The path ids of the exits Mira's map lists for the Docks Shop.
fn list_shop_exits_mira_knows(pack: &Path) -> Vec<String> {
    let session = spookery_engine::startup::peek(pack).unwrap();
    let places = session.build_map(&"mira".into()).unwrap();
    let shop = places
        .iter()
        .find(|place| place.name == "Docks Shop")
        .unwrap_or_else(|| panic!("no shop on the map: {places:?}"));
    shop.exits.iter().map(|exit| exit.path_id.clone()).collect()
}

/// The trapdoor under the shop's rug, and a `dig` verb on the shop and the street that sets
/// `found_trapdoor` on whoever digs. Mira starts in the shop and keeps no habits.
#[given(expr = "the shop has an exit revealed by the found_trapdoor flag")]
fn the_shop_has_a_trapdoor(world: &mut World) {
    let pack = support::copy_pack("docks", "map-last-seen");
    support::append(
        &pack.join("world/map.yaml"),
        "  - path: docks_shop -> cellar\n    id: trapdoor\n    revealed_by: found_trapdoor\n",
    );
    fs::write(
        pack.join("world/places/cellar.md"),
        "---\nschema: place\nid: cellar\nname: Cellar\n---\nUnder the shop.\n",
    )
    .unwrap();
    let dig = "  - id: dig
    when: { verb: dig }
    do:
      - flag: { of: self, id: found_trapdoor, value: true }";
    for place in ["docks_shop", "docks_street"] {
        super::round_play::add_place_rules(&pack, place, dig);
    }
    let path = pack.join("cast/mira.md");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replace("  eligible: true\n", "  eligible: false\n"),
    )
    .unwrap();
    support::edit_save(&pack, |ecs_world| {
        ecs_world
            .get_mut::<component::Position>(&entity::Id::Actor("mira".into()))
            .set("docks_shop")
            .unwrap();
    });
    world.pack = Some(pack);
}

#[given(expr = "Mira has visited the shop and left for the street")]
fn mira_has_visited_the_shop_and_left(world: &mut World) {
    play_as_mira(world.pack(), "wait", None);
    play_as_mira(world.pack(), "travel", Some("docks_shop.docks_street"));
    let session = spookery_engine::startup::peek(world.pack()).unwrap();
    assert_eq!(
        support::read_position_text(session.world(), "mira"),
        "docks_street"
    );
}

#[given(expr = "Mira is standing in the shop")]
fn mira_is_standing_in_the_shop(world: &mut World) {
    play_as_mira(world.pack(), "wait", None);
    assert!(!list_shop_exits_mira_knows(world.pack()).contains(&"trapdoor".to_string()));
}

#[when(expr = "Mira finds the trapdoor on the street")]
fn mira_finds_the_trapdoor_on_the_street(world: &mut World) {
    play_as_mira(world.pack(), "dig", None);
    let session = spookery_engine::startup::peek(world.pack()).unwrap();
    let (ecs_world, mira) = (session.world(), entity::Id::Actor("mira".into()));
    assert_eq!(
        support::read_position_text(ecs_world, "mira"),
        "docks_street"
    );
    let flags = ecs_world.reader().get::<component::Flag>(&mira);
    assert!(flags.contains("found_trapdoor"));
}

#[when(expr = "Mira finds the trapdoor")]
fn mira_finds_the_trapdoor(world: &mut World) {
    play_as_mira(world.pack(), "dig", None);
    let session = spookery_engine::startup::peek(world.pack()).unwrap();
    assert_eq!(
        support::read_position_text(session.world(), "mira"),
        "docks_shop"
    );
}

#[when(expr = "Mira walks back to the shop")]
fn mira_walks_back(world: &mut World) {
    play_as_mira(world.pack(), "travel", Some("docks_shop.docks_street"));
    let session = spookery_engine::startup::peek(world.pack()).unwrap();
    assert_eq!(
        support::read_position_text(session.world(), "mira"),
        "docks_shop"
    );
}

#[then(expr = "Mira's map shows the shop without the trapdoor")]
fn the_map_has_no_trapdoor(world: &mut World) {
    let exits = list_shop_exits_mira_knows(world.pack());
    assert_eq!(exits, ["docks_shop.docks_street", "stairs"]);
}

#[then(expr = "Mira's map shows the shop with the trapdoor")]
fn the_map_has_the_trapdoor(world: &mut World) {
    let exits = list_shop_exits_mira_knows(world.pack());
    assert_eq!(exits, ["docks_shop.docks_street", "stairs", "trapdoor"]);
}

#[then(expr = "Mira's map shows the shop with the trapdoor after that round")]
fn the_map_has_the_trapdoor_after_that_round(world: &mut World) {
    the_map_has_the_trapdoor(world);
}

/// Mira's view, then that of `gm`, a viewer that is no actor.
#[when(expr = "the GM's own seat is perceived")]
fn the_gms_own_seat_is_perceived(world: &mut World) {
    let pack = support::copy_pack("docks", "scope");
    world.pack_files_before = read_files(&pack);
    let session = spookery_engine::startup::peek(&pack).unwrap();
    session.perceive(&Presence::default(), "mira").unwrap();
    world.perceive_refusal = session.perceive(&Presence::default(), "gm").err();
    drop(session);
    world.pack = Some(pack);
}

#[then(expr = "the perceive is refused {word}")]
fn the_perceive_is_refused(world: &mut World, code: String) {
    let refusal = world.perceive_refusal.map(spookery_engine::Reason::as_str);
    assert_eq!(refusal, Some(code.as_str()));
}
