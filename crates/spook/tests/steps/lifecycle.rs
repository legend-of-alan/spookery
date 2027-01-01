//! Steps for one action lifecycle: start, pending, end and cooldown, on the docks pack.

use std::fs;

use cucumber::{given, then, when};
use spookery_engine::{component, entity, roll, Presence};

use super::save::open;
use super::triggers::read_world_flags;
use crate::support::{
    self, append, copy_pack, edit_save, load_defs, match_save_to_pack, read_act, replay_world,
};
use crate::World;

fn build_presence() -> Presence {
    Presence {
        players: 2,
        actors_present: vec!["rowan".into(), "wren".into()],
    }
}

fn commit_pair_round(session: &mut spookery_engine::Session) -> spookery_engine::round::Output {
    session
        .commit_round(&build_presence())
        .unwrap_or_else(|err| panic!("round: {err}"))
}

/// Queue `actor_id`'s `line`, or panic with its refusal.
fn queue(session: &mut spookery_engine::Session, actor_id: &str, line: &str) {
    let (verb, target) = support::split_verb_and_target(line);
    if let Err(refusal) =
        session.queue_player_verb(&build_presence(), &actor_id.into(), verb, target)
    {
        panic!("{line}: {}", refusal.code.as_str());
    }
}

fn add_verb(world: &World, rule: &str) {
    let pack = world.pack.as_ref().unwrap();
    append(&pack.join("rules/verbs.yaml"), rule);
    match_save_to_pack(pack);
}

#[given(expr = "a docks session with Rowan and Wren present in the shop")]
fn rowan_and_wren_in_the_shop(world: &mut World) {
    let pack = copy_pack("docks", "lifecycle");
    edit_save(&pack, |now| {
        support::set_area(now, "wren", "docks_shop");
    });
    world.pack = Some(pack);
}

#[given(expr = "Rowan holds the brass key")]
fn rowan_holds_the_brass_key(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    edit_save(pack, |now| support::give_item(now, "rowan", "brass_key"));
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

/// The verb sets the flag `shoved` on its target, and a story rule moves whoever gets that flag.
/// `destination` is `1,1 of their area`, or the tile of a `stairs` exit this gives the street.
#[given(regex = r#"^the rule "(\w+)" moves the actor it names to (.+)$"#)]
fn a_rule_moves_its_target(world: &mut World, verb: String, destination: String) {
    let pack = world.pack.as_ref().unwrap();
    let move_yaml = match destination.as_str() {
        "1,1 of their area" => "{ to: here, position: [1, 1], teleport: true }",
        "the street's own stairs" => {
            let street_path = pack.join("world/areas/docks_street.yaml");
            let gate_exit = "  - tile: [2, 0]\n    to_area: gate_yard\n";
            let stairs_exit = "  - id: stairs\n    tile: [2, 0]\n    to_area: gate_yard\n";
            crate::pack_copy::replace_in_file(&street_path, gate_exit, stairs_exit);
            "{ to: docks_street, position: [2, 0], teleport: true }"
        }
        _ => panic!("no such destination: {destination}"),
    };
    let rule = format!("\n  - id: {verb}\n    when: {{ verb: {verb}, target: actor }}\n    do:\n      - flag: {{ of: target, id: shoved, value: true }}\n");
    let story = format!("schema: story\nid: shoves\nrules:\n  - id: move_shoved\n    when: {{ change: {{ flag: shoved, becomes: true }} }}\n    do:\n      - move: {move_yaml}\n");
    let story_dir = pack.join("story");
    fs::create_dir_all(&story_dir).unwrap();
    fs::write(story_dir.join("shoves.yaml"), story).unwrap();
    add_verb(world, &rule);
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

#[then(expr = "{string} never ended and Rowan paid {int} rest")]
fn never_ended(world: &mut World, verb: String, rest: i64) {
    let now = replay_world(world.pack.as_ref().unwrap());
    let flags = now.reader().get::<component::Flag>(&entity::Id::World);
    let done = format!("{verb}_done");
    assert!(!flags.contains(&done), "{:?}", read_world_flags(&now));
    let act = read_act(&now, "rowan");
    assert_eq!(act.pending, None);
    assert_eq!(act.busy_until_ticks, None);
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

/// Commits one round with the named player's `line` queued, and keeps what Rowan saw in it.
#[when(regex = r#"^(Rowan|Wren|Harbormouse) plays "([^"]*)"$"#)]
fn player_plays(world: &mut World, name: String, line: String) {
    let pack = world.pack.as_ref().unwrap();
    let actor_id = support::resolve_id(&load_defs(pack), &name);
    let mut session = open(pack);
    queue(&mut session, &actor_id, &line);
    let output = commit_pair_round(&mut session);
    world.refusals = support::list_refusals(&output.reports);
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
    commit_pair_round(&mut session);
}

#[when(expr = "rounds pass until tick {int}")]
fn rounds_pass_until(world: &mut World, tick: u64) {
    let mut session = open(world.pack.as_ref().unwrap());
    while session.world().world_time < tick {
        let output = commit_pair_round(&mut session);
        world.refusals = support::list_refusals(&output.reports);
    }
    assert_eq!(session.world().world_time, tick);
}

#[then(expr = "the round refused Rowan's action with {word}")]
fn the_round_refused_rowan(world: &mut World, code: String) {
    assert_eq!(world.refusals, format!("rowan {code}"));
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

#[then(expr = "Wren's look shows Rowan")]
fn wrens_look_shows_rowan(world: &mut World) {
    let session = open(world.pack.as_ref().unwrap());
    let view = session.perceive(&build_presence(), "wren").unwrap();
    assert!(
        view.actors.iter().any(|actor| actor.id == "rowan"),
        "{:?}",
        view.actors
    );
}

#[then(expr = "Rowan's look and every area change Rowan saw last round name {string}")]
fn rowans_look_and_last_round_area_changes_name(world: &mut World, name: String) {
    let session = open(world.pack.as_ref().unwrap());
    let view = session.perceive(&build_presence(), "rowan").unwrap();
    assert_eq!(view.area.name, name);
    let changes = world.rowan_last_round_changes.iter();
    let area_changes: Vec<_> = (changes.into_iter())
        .filter(|change| change.component_id == "area")
        .collect();
    assert!(!area_changes.is_empty(), "Rowan saw no area change");
    for area_change in area_changes {
        assert_eq!(area_change.entry_name, name, "{area_change:?}");
    }
}

#[then(expr = "Rowan's look shows {string}")]
fn rowans_look_shows(world: &mut World, line: String) {
    let session = open(world.pack.as_ref().unwrap());
    let view = session.perceive(&build_presence(), "rowan").unwrap();
    assert_eq!(view.busy, line);
}

#[then(expr = "Rowan's {string} is refused {word} at once")]
fn refused_at_once(world: &mut World, line: String, code: String) {
    let mut session = open(world.pack.as_ref().unwrap());
    let refusal = session
        .queue_player_verb(&build_presence(), &"rowan".into(), &line, None)
        .expect_err("the line is refused");
    assert_eq!(refusal.code.as_str(), code);
    assert!(session.queued_intents().is_empty());
}

/// The code Rowan's player is refused with, when the verb is queued or when its round runs.
#[then(expr = "Rowan's {string} is refused {word}")]
fn rowans_line_is_refused(world: &mut World, line: String, code: String) {
    let mut session = open(world.pack.as_ref().unwrap());
    let (verb, target) = support::split_verb_and_target(&line);
    let refused = match session.queue_player_verb(&build_presence(), &"rowan".into(), verb, target)
    {
        Err(refusal) => refusal.code,
        Ok(_) => {
            let output = commit_pair_round(&mut session);
            let refused = output.reports.iter().find_map(|report| match report {
                roll::Report::Refused {
                    actor_id, refusal, ..
                } if actor_id == "rowan" => Some(refusal.code),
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
    let reports = commit_pair_round(&mut session).reports;
    let refused = (reports.iter()).any(|report| matches!(report, roll::Report::Refused { .. }));
    assert!(!refused, "{reports:?}");
}
