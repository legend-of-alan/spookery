//! What the GM's perceive shows of one place and of the whole world, and the scopes it refuses.

use cucumber::{then, when};
use spookery_engine::testing as support;
use spookery_engine::Presence;
use spookery_protocol::ExitSummary;

use crate::World;

/// Perceives `mira`, who exists, then `id`, on a fresh copy of the docks pack.
#[when(expr = "the GM perceives the actor {string}")]
fn the_gm_perceives_the_actor(world: &mut World, id: String) {
    let pack = support::copy_pack("docks", "scope");
    world.pack_files_before = support::read_files(&pack);
    let session = spookery_engine::peek(&pack).unwrap();
    session.perceive(&Presence::default(), "mira").unwrap();
    world.perceive_refusal = session.perceive(&Presence::default(), &id).err();
    drop(session);
    world.pack = Some(pack);
}

/// Perceives `docks_shop`, which exists, then `id`, on a fresh copy of the docks pack.
#[when(expr = "the GM perceives the place {string}")]
fn the_gm_perceives_the_place(world: &mut World, id: String) {
    let pack = support::copy_pack("docks", "scope");
    world.pack_files_before = support::read_files(&pack);
    let session = spookery_engine::peek(&pack).unwrap();
    session.perceive_place("docks_shop").unwrap();
    world.perceive_refusal = session.perceive_place(&id).err();
    drop(session);
    world.pack = Some(pack);
}

#[then(expr = "the perceive is refused {word}")]
fn the_perceive_is_refused(world: &mut World, code: String) {
    let refusal = world.perceive_refusal.map(spookery_engine::Reason::as_str);
    assert_eq!(refusal, Some(code.as_str()));
}

/// `exits` lists each path id, with ` locked` after a locked one, joined by `, `.
#[then(expr = "the place scope of the shop shows the exits {string}")]
fn the_place_scope_shows_the_exits(world: &mut World, exits: String) {
    let session = spookery_engine::peek(world.pack()).unwrap();
    let shop = session.perceive_place("docks_shop").unwrap();
    assert!(shop.actor_ids.contains(&"mira".to_string()), "{shop:?}");
    let render_exit = |exit: &ExitSummary| match exit.locked {
        true => format!("{} locked", exit.path_id),
        false => exit.path_id.clone(),
    };
    let listed: Vec<String> = shop.exits.iter().map(render_exit).collect();
    assert_eq!(listed.join(", "), exits);
}

/// `state` is `open` or `locked`, and the ends are the shop and Mira's rooms.
#[then(regex = "^the world scope shows the stairs (open|locked) from both ends$")]
fn the_world_scope_shows_the_stairs(world: &mut World, state: String) {
    let session = spookery_engine::peek(world.pack()).unwrap();
    let places = session.perceive_world().unwrap().places;
    let stairs: Vec<(&str, bool)> = (places.iter())
        .flat_map(|place| place.exits.iter().map(|exit| (place.id.as_str(), exit)))
        .filter(|(_, exit)| exit.path_id == "stairs")
        .map(|(place_id, exit)| (place_id, exit.locked))
        .collect();
    let is_locked = state == "locked";
    assert_eq!(
        stairs,
        [("docks_shop", is_locked), ("mira_rooms", is_locked)]
    );
}
