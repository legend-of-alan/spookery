//! Steps for change rules that fire after each action, on the docks pack.

use std::fs;

use cucumber::{given, then, when};
use spookery_engine::{component, entity, Presence};

use super::save::open;
use super::triggers::read_world_flags;
use crate::support::{self, append, copy_pack, edit_save, match_save_to_pack, replay_world};
use crate::World;

const PCS: [&str; 3] = ["rowan", "wren", "harbormouse"];

fn build_presence() -> Presence {
    Presence {
        players: 3,
        actors_present: PCS.iter().map(|id| (*id).into()).collect(),
    }
}

/// Queue each `(actor, verb)` in order, then commit one round. `refusals` lists the refusals
/// the round reported.
fn commit_in_one_round(world: &mut World, verbs: &[(&str, &str)]) {
    let mut session = open(world.pack.as_ref().unwrap());
    for (actor, verb) in verbs {
        if let Err(refusal) =
            session.queue_player_verb(&build_presence(), &(*actor).into(), verb, None)
        {
            panic!("{actor} {verb}: {}", refusal.code.as_str());
        }
    }
    let output = session
        .commit_round(&build_presence())
        .unwrap_or_else(|err| panic!("round: {err}"));
    world.refusals = super::items::list_refusals(&output.reports);
}

/// Add `verbs` to `rules/verbs.yaml` and `story/<id>.yaml` holding `rules`.
fn write_rules(world: &World, verbs: &str, story: &str, rules: &str) {
    let pack = world.pack.as_ref().unwrap();
    append(&pack.join("rules/verbs.yaml"), verbs);
    fs::create_dir_all(pack.join("story")).unwrap();
    fs::write(
        pack.join(format!("story/{story}.yaml")),
        format!("schema: story\nid: {story}\nrules:\n{rules}"),
    )
    .unwrap();
    match_save_to_pack(pack);
}

/// A verb that sets world flag `id` to `value`, when every condition in `if_` holds.
fn build_flag_verb(verb: &str, id: &str, value: bool, if_: &str) -> String {
    format!(
        "\n  - id: {verb}\n    when:\n      verb: {verb}\n{if_}    do:\n      - flag:\n          of: world\n          id: {id}\n          value: {value}\n"
    )
}

/// `if:` holding world flag `id` at `is`.
fn build_flag_if(id: &str, is: bool) -> String {
    format!("    if:\n      - flag:\n          of: world\n          id: {id}\n          is: {is}\n")
}

/// A change rule that sets world flag `then` when world flag `watch` becomes true and every
/// condition in `if_` holds.
fn build_chain_rule(id: &str, watch: &str, then: &str, if_: &str) -> String {
    format!(
        "  - id: {id}\n    when:\n      change:\n        flag: {watch}\n        becomes: true\n{if_}    do:\n      - flag:\n          of: world\n          id: {then}\n          value: true\n"
    )
}

#[given(expr = "a docks session with Rowan, Wren and Harbormouse present in the shop")]
fn three_in_the_shop(world: &mut World) {
    let pack = copy_pack("docks", "action-triggers");
    edit_save(&pack, |now| {
        for id in PCS {
            now.get_mut::<component::Position>(&entity::Id::Actor(id.into()))
                .set("docks_shop")
                .unwrap();
        }
    });
    world.pack = Some(pack);
}

#[given(expr = "a rule rings the bell whenever the cellar door opens")]
fn a_bell_on_the_cellar_door(world: &mut World) {
    let verbs = build_flag_verb("open_cellar", "cellar_open", true, "")
        + &build_flag_verb("close_cellar", "cellar_open", false, "");
    let ring = "  - id: ring\n    when:\n      change:\n        flag: cellar_open\n        becomes: true\n    do:\n      - meter:\n          of: rowan\n          id: vigor\n          add: 1\n";
    write_rules(world, &verbs, "cellar", ring);
}

#[when(expr = "Rowan opens the door, Wren closes it and Harbormouse opens it in the same round")]
fn open_close_open(world: &mut World) {
    commit_in_one_round(
        world,
        &[
            ("rowan", "open_cellar"),
            ("wren", "close_cellar"),
            ("harbormouse", "open_cellar"),
        ],
    );
}

#[then(expr = "the bell rings twice this round, raising Rowan's vigor by 2")]
fn the_bell_rings_twice(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let rowan = entity::Id::Actor("rowan".into());
    let vigor = support::read_meter_value(&defs, &now, &rowan, "vigor");
    assert_eq!(vigor, Ok(3));
}

#[given(expr = "a rule locks the gate when Rowan arrives in the street")]
fn a_gate_that_locks(world: &mut World) {
    let verbs = "\n  - id: go_street\n    when:\n      verb: go_street\n    do:\n      - move:\n          to: docks_street\n          teleport: true\n".to_string()
        + &build_flag_verb("go_gate", "gate_passed", true, &build_flag_if("gate_locked", false));
    let lock = "  - id: lock_gate\n    when:\n      change:\n        arrive: docks_street\n        subject: rowan\n    do:\n      - flag:\n          of: world\n          id: gate_locked\n          value: true\n";
    write_rules(world, &verbs, "gate", lock);
}

#[when(expr = "Rowan plays {string} and Wren plays {string} in the same round")]
fn rowan_and_wren_play(world: &mut World, rowan: String, wren: String) {
    commit_in_one_round(world, &[("rowan", &rowan), ("wren", &wren)]);
}

#[then(expr = "Wren is refused because the gate is locked")]
fn wren_is_refused(world: &mut World) {
    assert_eq!(world.refusals, "wren NOT_IN_SPEC");
    let now = replay_world(world.pack.as_ref().unwrap());
    assert_eq!(
        crate::support::read_position_text(&now, "rowan"),
        "docks_street"
    );
    assert!(now
        .reader()
        .get::<component::Flag>(&entity::Id::World)
        .contains("gate_locked"));
    assert!(!now
        .reader()
        .get::<component::Flag>(&entity::Id::World)
        .contains("gate_passed"));
}

#[given(expr = "two chains of 3 change rules, one started by pull and one by push")]
fn two_chains_of_three(world: &mut World) {
    let verbs =
        build_flag_verb("pull", "pulled", true, "") + &build_flag_verb("push", "pushed", true, "");
    let mut rules = String::new();
    for (verb, start_flag) in [("pull", "pulled"), ("push", "pushed")] {
        let mut watch = start_flag.to_string();
        for step in 1..=3 {
            let then = format!("{verb}_{step}");
            rules += &build_chain_rule(&format!("{verb}_step_{step}"), &watch, &then, "");
            watch = then;
        }
    }
    write_rules(world, &verbs, "chains", &rules);
}

#[then(expr = "all 6 change rules ran")]
fn all_chain_rules_ran(world: &mut World) {
    let now = replay_world(world.pack.as_ref().unwrap());
    let flags = now.reader().get::<component::Flag>(&entity::Id::World);
    for flag in ["pull_1", "pull_2", "pull_3", "push_1", "push_2", "push_3"] {
        assert!(flags.contains(flag), "{:?}", read_world_flags(&now));
    }
}
