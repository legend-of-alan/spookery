use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use spookery_engine::testing as support;
use spookery_engine::{component, entity, Presence};

use super::round_play;
use crate::World;

/// One round in which the GM has `actor` play `verb` at `target`, keeping the keys the GM sees
/// change. Rowan holds a seat, so the round is a short seated one.
fn play_verb(world: &mut World, actor: &str, verb: &str, target: Option<&str>) {
    let pack = world.pack().to_path_buf();
    let lock = spookery_engine::lock::take(&pack).unwrap();
    let (mut opened, _) =
        spookery_engine::startup::resume(&pack, lock).unwrap_or_else(|err| panic!("open: {err}"));
    let round = opened.world().round_index + 1;
    let intent = spookery_protocol::QueueArgs {
        id: Some(format!("{actor}-{round}")),
        round_index: None,
        actor_id: Some(actor.to_string()),
        verb_id: Some(verb.to_string()),
        target: target.map(str::to_string),
        message_to: None,
        rationale_code: "test".to_string(),
    };
    opened
        .queue_gm_intent(&spookery_engine::Presence::default(), intent, || {
            panic!("the GM chose the id")
        })
        .unwrap_or_else(|code| panic!("queue: {code}"));
    let wall = opened.world().last_round_at.clone();
    let seated = Presence {
        players: 1,
        actors_present: vec!["rowan".into()],
    };
    let output = opened
        .play(&seated, &wall)
        .unwrap_or_else(|err| panic!("play: {err}"));
    world.summary_lines = output.changed_keys;
}

/// Where `actor` stands in the pack's saved state.
fn read_saved_position_text(pack: &Path, actor: &str) -> String {
    support::read_position_text(spookery_engine::startup::peek(pack).unwrap().world(), actor)
}

fn is_stairs_open(pack: &Path) -> bool {
    let saved = spookery_engine::startup::peek(pack).unwrap();
    saved
        .world()
        .reader()
        .get::<component::Flag>(&entity::Id::Path("stairs".into()))
        .contains("open")
}

/// The docks pack with Mira on the street holding brass_key and keeping no habits, a `bolt`
/// verb in the shop that locks the exit it targets again, and a change rule that marks the world
/// `creaked` when a door opens.
#[given(expr = "the stair door in the shop needs brass_key")]
fn the_stair_door_needs_the_key(world: &mut World) {
    let pack = support::copy_pack("docks", "door");
    let bolt = "  - id: bolt
    when: { verb: bolt, target: path }
    do:
      - flag: { of: target, id: open, value: false }
  - id: creak
    when: { change: { flag: open, becomes: true } }
    do:
      - flag: { of: world, id: creaked, value: true }";
    round_play::add_place_rules(&pack, "docks_shop", bolt);
    let cast_file = pack.join("cast/mira.md");
    let text = fs::read_to_string(&cast_file).unwrap();
    fs::write(
        &cast_file,
        text.replace("  eligible: true\n", "  eligible: false\n"),
    )
    .unwrap();
    support::edit_save(&pack, |ecs_world| {
        ecs_world
            .get_mut::<component::Position>(&entity::Id::Actor("mira".into()))
            .set("docks_street")
            .unwrap();
        ecs_world
            .get_mut::<component::Item>(&entity::Id::Actor("mira".into()))
            .shift("brass_key", 1, None)
            .unwrap();
    });
    world.pack = Some(pack);
}

#[given(expr = "the stair door in the shop needs brass_key, and Mira holds it in her rooms")]
fn mira_has_the_key_in_her_rooms(world: &mut World) {
    the_stair_door_needs_the_key(world);
    support::edit_save(world.pack(), |ecs_world| {
        (ecs_world.get_mut::<component::Position>(&entity::Id::Actor("mira".into())))
            .set("mira_rooms")
            .unwrap();
    });
    assert!(!is_stairs_open(world.pack()));
}

#[given(expr = "the pack allows {int} state keys per round, as many as a wait spends")]
fn the_round_has_room_only_for_a_wait(world: &mut World, limit: u64) {
    round_play::set_budget(world.pack(), "max_state_keys_mutated", limit);
    support::match_save_to_pack(world.pack());
}

#[when(expr = "Aldric waits a round")]
fn aldric_waits_a_round(world: &mut World) {
    play_verb(world, "aldric", "wait", None);
}

#[when(expr = "Mira arrives at the shop holding brass_key")]
fn mira_arrives_with_the_key(world: &mut World) {
    assert!(!is_stairs_open(world.pack()));
    play_verb(world, "mira", "travel", Some("docks_shop.docks_street"));
    assert_eq!(read_saved_position_text(world.pack(), "mira"), "docks_shop");
}

#[given(expr = "Mira opened the stair door")]
fn mira_opened_the_door(world: &mut World) {
    the_stair_door_needs_the_key(world);
    mira_arrives_with_the_key(world);
    play_verb(world, "mira", "travel", Some("docks_shop.docks_street"));
    assert_eq!(
        read_saved_position_text(world.pack(), "mira"),
        "docks_street"
    );
    assert!(is_stairs_open(world.pack()));
}

#[then(expr = "after that round the stair door is open")]
fn the_door_is_open(world: &mut World) {
    assert!(is_stairs_open(world.pack()));
}

#[then(expr = "after that round the stair door is locked")]
fn the_door_is_locked(world: &mut World) {
    assert!(!is_stairs_open(world.pack()));
}

#[then(expr = "the GM sees {string} and {string} change")]
fn the_gm_sees_both_change(world: &mut World, door: String, place: String) {
    for key in [door, place] {
        assert!(
            world.summary_lines.contains(&key),
            "{key}: {:?}",
            world.summary_lines
        );
    }
}

#[when(expr = "Mira drops brass_key")]
fn mira_drops_the_key(world: &mut World) {
    play_verb(world, "mira", "drop", Some("brass_key"));
    let saved = spookery_engine::startup::peek(world.pack()).unwrap();
    let mira = entity::Id::Actor("mira".into());
    let items = saved.world().reader().get::<component::Item>(&mira);
    assert!(!items.contains("brass_key"));
}

#[then(expr = "Mira can still take the stairs")]
fn mira_takes_the_stairs(world: &mut World) {
    play_verb(world, "mira", "travel", Some("stairs"));
    assert_eq!(read_saved_position_text(world.pack(), "mira"), "mira_rooms");
}

#[then(expr = "the stair door is open from Mira's rooms too")]
fn the_door_is_open_from_the_rooms(world: &mut World) {
    let saved = spookery_engine::startup::peek(world.pack()).unwrap();
    let view = saved.perceive(&Presence::default(), "mira").unwrap();
    assert_eq!(view.place.place_id, "mira_rooms");
    let stairs = view
        .place
        .exits
        .iter()
        .find(|exit| exit.path_id == "stairs");
    assert!(!stairs.unwrap().locked, "{:?}", view.place.exits);
}

#[when(expr = "Aldric, who has no key, takes the stairs")]
fn aldric_takes_the_stairs(world: &mut World) {
    let saved = spookery_engine::startup::peek(world.pack()).unwrap();
    let aldric = entity::Id::Actor("aldric".into());
    let items = saved.world().reader().get::<component::Item>(&aldric);
    assert!(!items.contains("brass_key"));
    drop(saved);
    play_verb(world, "aldric", "travel", Some("stairs"));
}

#[then(expr = "Aldric reaches Mira's rooms")]
fn aldric_reaches_the_rooms(world: &mut World) {
    assert_eq!(
        read_saved_position_text(world.pack(), "aldric"),
        "mira_rooms"
    );
}

#[when(
    expr = "Aldric bolts the stairs, whose flag effect on its target sets open on path:stairs to false"
)]
fn a_rule_locks_the_door(world: &mut World) {
    play_verb(world, "aldric", "bolt", Some("stairs"));
    assert!(!is_stairs_open(world.pack()));
}

#[then(expr = "the GM's travel for Aldric up the stairs is refused NO_EXIT at once")]
fn the_door_refuses_aldric(world: &mut World) {
    let lock = spookery_engine::lock::take(world.pack()).unwrap();
    let (mut opened, _) = spookery_engine::startup::resume(world.pack(), lock).unwrap();
    let intent = spookery_protocol::QueueArgs {
        id: Some("aldric-stairs".to_string()),
        round_index: None,
        actor_id: Some("aldric".to_string()),
        verb_id: Some("travel".to_string()),
        target: Some("stairs".to_string()),
        message_to: None,
        rationale_code: "test".to_string(),
    };
    let queued = opened.queue_gm_intent(&Presence::default(), intent, || {
        panic!("the GM chose the id")
    });
    assert_eq!(queued.unwrap_err(), spookery_engine::Reason::NoExit);
    assert!(opened.queued_intents().is_empty());
    drop(opened);
    assert_eq!(
        read_saved_position_text(world.pack(), "aldric"),
        "docks_shop"
    );
}

#[then(expr = "it opens again only when someone holding brass_key is in the shop")]
fn it_opens_again_with_the_key(world: &mut World) {
    play_verb(world, "aldric", "wait", None);
    assert!(
        !is_stairs_open(world.pack()),
        "a round with no key opened it"
    );
    play_verb(world, "mira", "travel", Some("docks_shop.docks_street"));
    assert!(is_stairs_open(world.pack()));
}

#[then(expr = "a change rule watching open has run in that round")]
fn the_watch_ran(world: &mut World) {
    let saved = spookery_engine::startup::peek(world.pack()).unwrap();
    assert!(saved
        .world()
        .reader()
        .get::<component::Flag>(&entity::Id::World)
        .contains("creaked"));
}
