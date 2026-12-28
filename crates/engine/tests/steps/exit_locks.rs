//! Steps for exits whose `if` reads who asks and the world as it stands.

use std::fs;

use cucumber::{given, then, when};
use spookery_engine::testing as support;
use spookery_engine::{Presence, Reason};

use super::map::commit_as;
use crate::World;

#[given(expr = "Mira stands in the shop holding brass_key")]
fn mira_stands_in_the_shop_with_the_key(world: &mut World) {
    let pack = support::copy_pack("docks", "exit-lock");
    super::map::stop_miras_habits(&pack);
    support::edit_save(&pack, |writer| {
        support::set_area(writer, "mira", "docks_shop");
        support::give_item(writer, "mira", "brass_key");
    });
    world.pack = Some(pack);
}

/// The `if` of the shop's stairs reads a held key and the world flag `unbarred`, `first` of them
/// first. The verbs `unbar` and `bar` set and clear the flag.
#[given(
    regex = r"^the stairs need (any|not all) of (the actor's brass_key|the unbarred flag) and .*$"
)]
fn the_stairs_need_some(world: &mut World, group: String, first: String) {
    let pack = support::copy_pack("docks", "exit-lock-group");
    let key = "{ has_item: { subject: self, id: brass_key } }";
    let flag = "{ flag: { of: world, id: unbarred, is: true } }";
    let conds = match first.as_str() {
        "the actor's brass_key" => [key, flag],
        _ => [flag, key],
    };
    let path = pack.join("world/areas/docks_shop.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let key_cond = "      - has_item:\n          subject: self\n          id: brass_key\n";
    assert!(text.contains(key_cond), "the stairs ask for no key");
    let conds = conds.join(", ");
    let group_yaml = match group.as_str() {
        "any" => format!("      - any: [{conds}]\n"),
        _ => format!("      - not: {{ all: [{conds}] }}\n"),
    };
    fs::write(&path, text.replacen(key_cond, &group_yaml, 1)).unwrap();
    for (verb_id, value) in [("unbar", true), ("bar", false)] {
        let rule = format!("\n  - id: {verb_id}\n    when: {{ verb: {verb_id} }}\n    do:\n      - flag: {{ of: world, id: unbarred, value: {value} }}\n");
        support::append(&pack.join("rules/verbs.yaml"), &rule);
    }
    support::match_save_to_pack(&pack);
    world.pack = Some(pack);
}

#[when(regex = r"^Aldric (unbars|bars) the stairs$")]
fn aldric_bars_or_unbars(world: &mut World, verb: String) {
    commit_as(world.pack(), "aldric", verb.trim_end_matches('s'), None);
}

#[when(regex = r"^Mira (drops|takes|travels) (\w+)$")]
fn mira_acts(world: &mut World, verb: String, target: String) {
    commit_as(
        world.pack(),
        "mira",
        verb.trim_end_matches('s'),
        Some(&target),
    );
}

fn are_stairs_locked(world: &World, actor_id: &str) -> bool {
    let session = spookery_engine::peek(world.pack()).unwrap();
    let view = session.perceive(&Presence::default(), actor_id).unwrap();
    let stairs = view.area.exits.iter().find(|exit| exit.id == "stairs");
    stairs.expect("the stairs").locked
}

#[then(expr = "the stairs are open to Mira and locked to Aldric")]
fn the_stairs_are_open_to_mira_alone(world: &mut World) {
    assert!(!are_stairs_locked(world, "mira"));
    assert!(are_stairs_locked(world, "aldric"));
}

#[then(expr = "the GM's travel for Mira up the stairs is refused NO_EXIT at once")]
fn the_stairs_refuse_mira(world: &mut World) {
    let mut session = support::resume(world.pack());
    let intent = super::rounds::build_intent("mira-stairs", "mira", "travel", Some("stairs"));
    let queued = session.queue_gm_intent(&Presence::default(), intent, || {
        panic!("the GM chose the id")
    });
    assert_eq!(queued.unwrap_err(), Reason::NoExit);
    assert!(session.queued_intents().is_empty());
}
