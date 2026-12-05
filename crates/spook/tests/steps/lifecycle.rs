//! Steps for one action lifecycle: start, pending, end and cooldown, on the docks pack.

use std::fs;

use cucumber::{given, then, when};
use spookery_engine::{component, entity, roll, Presence};

use super::rules::split_line;
use super::save::open;
use super::save::resolve_id;
use super::travel::give_key_and_open_stairs;
use super::triggers::read_world_flags;
use crate::support::{
    append, copy_pack, edit_save, load_defs, match_save_to_pack, read_act, replay_world,
};
use crate::World;

fn build_rowan_and_wren_presence() -> Presence {
    Presence {
        players: 2,
        actors_present: vec!["rowan".into(), "wren".into()],
    }
}

fn play(session: &mut spookery_engine::Session) -> spookery_engine::round::Output {
    let last_round_at = session.world().last_round_at.clone();
    session
        .play(&build_rowan_and_wren_presence(), &last_round_at)
        .unwrap_or_else(|err| panic!("round: {err}"))
}

/// Queue `actor_id`'s `line`, or panic with its refusal.
fn queue(session: &mut spookery_engine::Session, actor_id: &str, line: &str) {
    let (verb, target) = line
        .split_once(' ')
        .map_or((line, None), |(v, t)| (v, Some(t)));
    if let Err(refusal) = session.queue_player_verb(
        &build_rowan_and_wren_presence(),
        &actor_id.into(),
        verb,
        target,
    ) {
        panic!("{line}: {}", refusal.code.as_str());
    }
}

fn add_verb(world: &World, rule: &str) {
    let pack = world.pack.as_ref().unwrap();
    append(&pack.join("rules/verbs.yaml"), rule);
    match_save_to_pack(pack);
}

#[given(expr = "a docks session with Rowan and Wren claimed in the shop")]
fn rowan_and_wren_in_the_shop(world: &mut World) {
    let pack = copy_pack("docks", "lifecycle");
    edit_save(&pack, |now| {
        now.get_mut::<component::Position>(&entity::Id::Actor("wren".into()))
            .set("docks_shop")
            .unwrap();
    });
    world.pack = Some(pack);
}

#[given(expr = "the stairs take {int} ticks and Rowan holds the brass key")]
fn the_stairs_take(world: &mut World, ticks: u64) {
    let pack = world.pack.clone().unwrap();
    super::pack_copy::replace_in_file(
        &pack.join("world/map.yaml"),
        "    name: stairs\n    cost:\n      ticks: 2\n",
        &format!("    name: stairs\n    cost:\n      ticks: {ticks}\n"),
    );
    edit_save(&pack, give_key_and_open_stairs);
}

#[given(expr = "the two-way path between the shop and the street takes {int} ticks")]
fn the_shop_street_path_takes(world: &mut World, ticks: u64) {
    let pack = world.pack.clone().unwrap();
    super::pack_copy::replace_in_file(
        &pack.join("world/map.yaml"),
        "  - path: docks_shop <-> docks_street\n",
        &format!("  - path: docks_shop <-> docks_street\n    cost:\n      ticks: {ticks}\n"),
    );
    match_save_to_pack(&pack);
}

#[given(expr = "the rule {string} teleports Rowan to mira_rooms and takes {int} ticks")]
fn a_timed_teleport(world: &mut World, verb: String, ticks: u64) {
    add_verb(
        world,
        &format!(
            "\n  - id: {verb}\n    when:\n      verb: {verb}\n    cost:\n      ticks: {ticks}\n    do:\n      - move:\n          to: mira_rooms\n          teleport: true\n"
        ),
    );
}

#[given(expr = "the rule {string} takes {int} ticks and has a cooldown of {int} ticks")]
fn a_cooldown(world: &mut World, verb: String, ticks: u64, cooldown_ticks: u64) {
    add_verb(
        world,
        &format!(
            "\n  - id: {verb}\n    when:\n      verb: {verb}\n    cost:\n      ticks: {ticks}\n    cooldown_ticks: {cooldown_ticks}\n    do: []\n"
        ),
    );
}

#[given(expr = "the rule {string} does not count its start as an act")]
fn a_free_start(world: &mut World, verb: String) {
    let free = "    start:\n      counts_as_act: false\n";
    add_verb(world, &build_timed_verb(&verb, 0, free));
}

/// A timed rule whose end sets the world flag `<verb>_done`.
fn build_timed_verb(verb: &str, ticks: u64, extra: &str) -> String {
    format!(
        "
  - id: {verb}
    when:
      verb: {verb}
    cost:
      ticks: {ticks}
{extra}    do:
      - flag:
          of: world
          id: {verb}_done
          value: true
"
    )
}

#[given(expr = "the rule {string} takes {int} ticks")]
fn a_timed_rule(world: &mut World, verb: String, ticks: u64) {
    add_verb(world, &build_timed_verb(&verb, ticks, ""));
}

#[given(expr = "the rule {string} takes {int} ticks, is cancellable and costs {int} rest")]
fn a_cancellable_rule(world: &mut World, verb: String, ticks: u64, rest: u64) {
    let extra = format!(
        "      meters:
        rest: {rest}
    cancellable: true
"
    );
    add_verb(world, &build_timed_verb(&verb, ticks, &extra));
}

#[given(expr = "the rule \"travel\" is cancellable")]
fn travel_is_cancellable(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    let path = pack.join("rules/verbs.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let next = text.replace(
        "      target: path
    do:
      - move:
          via: target
",
        "      target: path
    cancellable: true
    do:
      - move:
          via: target
",
    );
    assert_ne!(next, text, "the travel rule moved");
    fs::write(&path, next).unwrap();
    match_save_to_pack(pack);
}

#[then(expr = "{string} never ended and Rowan paid {int} rest")]
fn never_ended(world: &mut World, verb: String, rest: i64) {
    let now = replay_world(world.pack.as_ref().unwrap());
    let flags = now.reader().get::<component::Flag>(&entity::Id::World);
    let done = format!("{verb}_done");
    assert!(!flags.contains(&done), "{:?}", read_world_flags(&now));
    let act = read_act(&now, "rowan");
    assert_eq!(act.pending, None);
    assert_eq!(act.busy_until, None);
    let rowan = entity::Id::Actor("rowan".into());
    let meters = now.reader().get::<component::Meter>(&rowan);
    let meter = meters.get("rest").unwrap();
    assert_eq!(meter.base + meter.offset, 3 - rest);
}

#[then(expr = "{string} ended")]
fn ended(world: &mut World, verb: String) {
    let now = replay_world(world.pack.as_ref().unwrap());
    let flags = now.reader().get::<component::Flag>(&entity::Id::World);
    let done = format!("{verb}_done");
    assert!(flags.contains(&done), "{:?}", read_world_flags(&now));
}

/// Plays one round with the named player's `line` queued, and keeps what Rowan saw in it.
#[when(regex = r#"^(Rowan|Wren) plays "([^"]*)"$"#)]
fn player_plays(world: &mut World, name: String, line: String) {
    let pack = world.pack.as_ref().unwrap();
    let actor_id = resolve_id(&load_defs(pack), &name);
    let mut session = open(pack);
    queue(&mut session, &actor_id, &line);
    let output = play(&mut session);
    let rowan_seen = output
        .seen
        .into_iter()
        .find(|seen| seen.viewer_id == *"rowan");
    world.rowan_last_round_changes = rowan_seen.map(|seen| seen.changes).unwrap_or_default();
}

#[when(expr = "Rowan plays {string} and {string} in the same round")]
fn rowan_plays_both(world: &mut World, first: String, second: String) {
    let mut session = open(world.pack.as_ref().unwrap());
    queue(&mut session, "rowan", &first);
    queue(&mut session, "rowan", &second);
    play(&mut session);
}

#[when(expr = "rounds pass until tick {int}")]
fn rounds_pass_until(world: &mut World, tick: u64) {
    let mut session = open(world.pack.as_ref().unwrap());
    while session.world().world_time < tick {
        play(&mut session);
    }
    assert_eq!(session.world().world_time, tick);
}

#[then(expr = "Rowan holds {int} {word}")]
fn rowan_holds(world: &mut World, count: u32, id: String) {
    let now = replay_world(world.pack.as_ref().unwrap());
    let rowan = entity::Id::Actor("rowan".into());
    let count_now = now.reader().get::<component::Item>(&rowan).get(&id);
    assert_eq!(count_now.copied().unwrap_or(0), count);
}

#[then(expr = "Rowan has used no act")]
fn rowan_used_no_act(world: &mut World) {
    let now = replay_world(world.pack.as_ref().unwrap());
    assert_eq!(read_act(&now, "rowan").last_act_round, 0);
}

#[then(expr = "Rowan has used the act of round {int}")]
fn rowan_used_the_act(world: &mut World, round: u64) {
    let now = replay_world(world.pack.as_ref().unwrap());
    assert_eq!(read_act(&now, "rowan").last_act_round, round);
}

#[then(expr = "Wren's look does not show Rowan")]
fn wrens_look_does_not_show_rowan(world: &mut World) {
    let session = open(world.pack.as_ref().unwrap());
    let view = session
        .perceive(&build_rowan_and_wren_presence(), "wren")
        .unwrap();
    assert!(
        !view.visible_actor_ids.iter().any(|id| id == "rowan"),
        "{:?}",
        view.visible_actor_ids
    );
}

#[then(expr = "Rowan's look and every place change Rowan saw last round name {string}")]
fn rowans_look_and_last_round_place_changes_name(world: &mut World, name: String) {
    let session = open(world.pack.as_ref().unwrap());
    let view = session
        .perceive(&build_rowan_and_wren_presence(), "rowan")
        .unwrap();
    assert_eq!(view.place.name, name);
    let changes = world.rowan_last_round_changes.iter();
    let place_changes: Vec<_> = (changes.into_iter())
        .filter(|change| change.component_id == "place")
        .collect();
    assert!(!place_changes.is_empty(), "Rowan saw no place change");
    for place_change in place_changes {
        assert_eq!(place_change.entry_name, name, "{place_change:?}");
    }
}

#[then(expr = "Rowan's look shows {string}")]
fn rowans_look_shows(world: &mut World, line: String) {
    let session = open(world.pack.as_ref().unwrap());
    let view = session
        .perceive(&build_rowan_and_wren_presence(), "rowan")
        .unwrap();
    assert_eq!(view.busy, line);
}

#[then(
    expr = "the street exit shows {int} ticks to Rowan and {int} to Wren, who carries no assassination_debt"
)]
fn the_street_exit_shows(world: &mut World, rowan_ticks: u64, wren_ticks: u64) {
    let session = open(world.pack.as_ref().unwrap());
    let street_ticks = |viewer_id| {
        let view = session
            .perceive(&build_rowan_and_wren_presence(), viewer_id)
            .unwrap();
        let street =
            (view.place.exits.iter()).find(|exit| exit.path_id == "docks_shop.docks_street");
        street.unwrap().ticks
    };
    assert_eq!(street_ticks("rowan"), rowan_ticks);
    assert_eq!(street_ticks("wren"), wren_ticks);
}

#[then(expr = "Rowan's {string} is refused {word} at once")]
fn refused_at_once(world: &mut World, line: String, code: String) {
    let mut session = open(world.pack.as_ref().unwrap());
    let refusal = session
        .queue_player_verb(
            &build_rowan_and_wren_presence(),
            &"rowan".into(),
            &line,
            None,
        )
        .expect_err("the line is refused");
    assert_eq!(refusal.code.as_str(), code);
    assert!(session.queued_intents().is_empty());
}

/// The code Rowan's player is refused with, when the verb is queued or when its round runs.
#[then(expr = "Rowan's {string} is refused {word}")]
fn rowans_line_is_refused(world: &mut World, line: String, code: String) {
    let mut session = open(world.pack.as_ref().unwrap());
    let (verb, target) = split_line(&line);
    let refused = match session.queue_player_verb(
        &build_rowan_and_wren_presence(),
        &"rowan".into(),
        verb,
        target,
    ) {
        Err(refusal) => refusal.code,
        Ok(_) => {
            let output = play(&mut session);
            let refused = output.reports.iter().find_map(|report| match report {
                roll::Report::Refused { actor_id, refusal } if actor_id == "rowan" => {
                    Some(refusal.code)
                }
                _ => None,
            });
            refused.unwrap_or_else(|| panic!("{line} was not refused"))
        }
    };
    assert_eq!(refused.as_str(), code);
}

#[when(expr = "the pack drops the rule {string}")]
fn the_pack_drops_the_rule(world: &mut World, rule_id: String) {
    let path = world.pack.as_ref().unwrap().join("rules/verbs.yaml");
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read verbs: {err}"));
    let at = text
        .find(&format!("\n  - id: {rule_id}\n"))
        .unwrap_or_else(|| panic!("no rule {rule_id}\n{text}"));
    fs::write(&path, &text[..=at]).unwrap_or_else(|err| panic!("write verbs: {err}"));
}

#[then(expr = "Rowan's {string} lands")]
fn rowans_line_lands(world: &mut World, line: String) {
    let mut session = open(world.pack.as_ref().unwrap());
    queue(&mut session, "rowan", &line);
    let reports = play(&mut session).reports;
    let refused = (reports.iter()).any(|report| matches!(report, roll::Report::Refused { .. }));
    assert!(!refused, "{reports:?}");
}
