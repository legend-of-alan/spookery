//! Modifiers: stacks per application, ticks added on reapply, and one expiry.

use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use spookery_engine::testing::{match_save_to_pack, replay_world};
use spookery_engine::{component, entity, Meter, Modifier};
use spookery_protocol::ChangeValue;

use super::host;
use super::meters::{assert_refused, run_check};
use super::pack_copy::{add_verb, replace_in_file};
use super::triggers::{
    build_intent, commit_intents, edit_save_and_presence, list_seen, set_present, CommittedRound,
};
use crate::support::{self, copy_pack};
use crate::World;

/// Add a row to `rules/modifiers.yaml`, writing the file first when the pack has none.
pub(super) fn add_modifier(pack: &Path, id: &str, meter: &str, extra: &str) {
    let path = pack.join("rules/modifiers.yaml");
    let mut text =
        fs::read_to_string(&path).unwrap_or_else(|_| "schema: modifiers\nmodifiers:\n".into());
    text.push_str(&format!("  - id: {id}\n    meter: {meter}\n{extra}"));
    fs::write(path, text).unwrap();
    match_save_to_pack(pack);
}

/// A verb that applies each `(modifier, add)` to `to` for 10 ticks: its target, or the actor using it.
fn add_ten_tick_verb(pack: &Path, verb: &str, to: &str, applies: &[(&str, i64)]) {
    add_timed_verb(pack, verb, to, applies, 10);
}

/// As `add_ten_tick_verb`, with each effect lasting `ticks`.
fn add_timed_verb(pack: &Path, verb: &str, to: &str, applies: &[(&str, i64)], ticks: u64) {
    let target = if to == "target" {
        "\n      target: actor"
    } else {
        ""
    };
    let effects: String = applies
        .iter()
        .map(|(id, add)| {
            format!("      - modifier:\n          to: {to}\n          id: {id}\n          add: {add}\n          ticks: {ticks}\n")
        })
        .collect();
    add_verb(
        pack,
        &format!("\n  - id: {verb}\n    when:\n      verb: {verb}{target}\n    do:\n{effects}"),
    );
    match_save_to_pack(pack);
}

/// Commit one round of these `(actor, verb)` pairs, each aimed at rowan.
fn hit_rowan(world: &mut World, verbs: &[(&str, &str)]) {
    let pack = world.pack.clone().unwrap();
    let intents = verbs
        .iter()
        .enumerate()
        .map(|(n, (actor, verb))| build_intent(&format!("hit-{n}"), actor, verb, Some("rowan")))
        .collect();
    let committed = commit_intents(world, &pack, intents);
    keep_seen_changes(world, committed);
}

/// Keep the keys the GM and each player saw change in `committed`, and rowan's vigor before and
/// after it as rowan reads it.
fn keep_seen_changes(world: &mut World, committed: CommittedRound) {
    let rowan_vigor = (committed.changes.iter())
        .filter(|(viewer, _)| viewer == "rowan")
        .flat_map(|(_, changes)| changes)
        .find(|change| change.entity_id == "rowan" && change.entry_id == "vigor");
    let read_number = |value: &Option<ChangeValue>| value.as_ref()?.as_number();
    world.vigor_change =
        rowan_vigor.map(|change| (read_number(&change.before), read_number(&change.after)));
    world.summary = committed.changed_keys;
    world.seen = committed.seen;
}

fn read_held(pack: &Path, id: &str) -> Option<Modifier> {
    let now = replay_world(pack);
    let rowan = entity::Id::Actor("rowan".into());
    now.reader().get::<Modifier>(&rowan).get(id).cloned()
}

fn read_stacks(pack: &Path, id: &str) -> Vec<i64> {
    read_held(pack, id)
        .map(|modifier| modifier.stacks)
        .unwrap_or_default()
}

/// How far rowan's modifiers hold meter `meter_id` below its stored base and offset.
fn read_meter_drop(pack: &Path, meter_id: &str) -> i64 {
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let entity_id = entity::Id::Actor("rowan".into());
    let meters = now.reader().get::<Meter>(&entity_id);
    let Meter { base, offset } = *meters.get(meter_id).unwrap();
    let value = support::read_meter_value(&defs, &now, &entity_id, meter_id);
    base + offset - value.unwrap()
}

/// Ticks from the latest round until modifier `id` expires.
fn count_ticks_left(pack: &Path, id: &str) -> u64 {
    let until = read_held(pack, id).unwrap().until;
    until.saturating_sub(replay_world(pack).world_time)
}

/// Give rowan these stacks of modifier `id`, expiring `left_ticks` from now, the longest so far.
fn hold(pack: &Path, id: &str, stacks: Vec<i64>, left_ticks: u64) {
    let defs = support::load_defs(pack);
    support::edit_save(pack, |now| {
        let until_ticks = now.world_time + left_ticks;
        let modifier = Modifier {
            meter_id: defs.modifiers[id].meter_id.clone(),
            until: until_ticks,
            max_ticks: left_ticks,
            stacks,
        };
        let rowan = entity::Id::Actor("rowan".into());
        now.get_mut::<Modifier>(&rowan)
            .set(id, Some(modifier))
            .unwrap();
    });
}

fn parse_numbers(list: &str) -> Vec<i64> {
    list.split([',', ' '])
        .filter(|word| !word.is_empty() && *word != "and")
        .map(|word| word.parse().unwrap())
        .collect()
}

#[given(
    expr = "the docks pack with one-tick rounds and rowan's vigor at 20, with three PCs in the shop"
)]
fn docks_with_one_tick_rounds(world: &mut World) {
    let pack = copy_pack("docks", "modifiers");
    support::add_time_key(&pack, "live_ticks_per_round", "1");
    let defs = support::load_defs(&pack);
    edit_save_and_presence(world, &pack, |now, presence| {
        support::set_position(now, "wren", "docks_shop");
        support::set_position(now, "harbormouse", "docks_shop");
        support::set_position(now, "rowan", "docks_shop");
        support::edit_meter(&defs, now, "rowan", "vigor", |vigor| vigor.base = 20);
        set_present(presence, &["harbormouse", "rowan", "wren"]);
    });
    world.pack = Some(pack);
}

#[given(expr = "{string} modifies {word} and has max_stacks {int}")]
fn modifier_with_a_cap(world: &mut World, id: String, meter: String, cap: i64) {
    add_modifier(
        host::find_pack(world),
        &id,
        &meter,
        &format!("    max_stacks: {cap}\n"),
    );
}

#[given(expr = "{string} modifies {word} and has no max_stacks")]
fn modifier_without_a_cap(world: &mut World, id: String, meter: String) {
    add_modifier(host::find_pack(world), &id, &meter, "");
}

#[given(expr = "{string} is a hidden modifier of vigor")]
fn hidden_modifier(world: &mut World, id: String) {
    add_modifier(host::find_pack(world), &id, "vigor", "    hidden: true\n");
}

#[given(
    expr = "the jab verb applies fatigue -1 and the slam verb applies fatigue -2, each for 10 ticks"
)]
fn jab_and_slam(world: &mut World) {
    add_ten_tick_verb(host::find_pack(world), "jab", "target", &[("fatigue", -1)]);
    add_ten_tick_verb(host::find_pack(world), "slam", "target", &[("fatigue", -2)]);
}

#[given(
    regex = r"^rowan has \d+ stacks of (\w+) of (-?\d+(?:, -?\d+)* and -?\d+), with (\d+) ticks left$"
)]
fn rowan_holds_these_stacks(world: &mut World, id: String, list: String, left: u64) {
    hold(host::find_pack(world), &id, parse_numbers(&list), left);
}

#[given(regex = r"^rowan has (\d+) stacks of (\w+) of (-?\d+) each, with (\d+) ticks left$")]
fn rowan_holds_even_stacks(world: &mut World, count: usize, id: String, add: i64, left: u64) {
    hold(host::find_pack(world), &id, vec![add; count], left);
}

#[given(regex = r"^rowan has (\d+) stacks of (\w+)$")]
fn rowan_holds_fresh_stacks(world: &mut World, count: usize, id: String) {
    hold(host::find_pack(world), &id, vec![-1; count], 10);
}

#[given(expr = "rowan has 3 stacks of fatigue and 1 of soaked")]
fn rowan_holds_fatigue_and_soaked(world: &mut World) {
    hold(host::find_pack(world), "fatigue", vec![-1, -2, -1], 1000);
    hold(host::find_pack(world), "soaked", vec![-1], 1000);
}

#[given(expr = "{string} modifies sight by -1 and {string} modifies sight by -2")]
fn rain_and_fog_lower_sight(world: &mut World, rain: String, fog: String) {
    let pack = world.pack.clone().unwrap();
    let path = pack.join("rules/meters.yaml");
    let mut meters = fs::read_to_string(&path).unwrap();
    meters.push_str("  - id: sight\n    min: 0\n    base_cap: 10\n    max: 10\n    base: 5\n");
    fs::write(path, meters).unwrap();
    support::edit_save(&pack, |now| {
        let actors = now.reader().query::<&component::ControlType>();
        let actor_ids: Vec<_> = actors.iter().map(|(id, _)| id.clone()).collect();
        for actor_id in actor_ids {
            support::put_meter(now, &actor_id, "sight", 5);
        }
    });
    add_modifier(&pack, &rain, "sight", "");
    add_modifier(&pack, &fog, "sight", "");
    add_ten_tick_verb(&pack, "weather", "self", &[(&rain, -1), (&fog, -2)]);
}

#[when(expr = "rowan is hit by the jab and then the slam in one round")]
fn rowan_is_jabbed_and_slammed(world: &mut World) {
    hit_rowan(world, &[("wren", "jab"), ("harbormouse", "slam")]);
}

#[when(regex = r"^the (\w+) applies (\w+) (-?\d+) for (\d+) ticks$")]
fn a_verb_applies(world: &mut World, verb: String, id: String, add: i64, ticks: u64) {
    add_timed_verb(
        host::find_pack(world),
        &verb,
        "target",
        &[(&id, add)],
        ticks,
    );
    hit_rowan(world, &[("wren", &verb)]);
}

#[when(regex = r"^the (\w+)'s (\d+) ticks pass with no reapply$")]
fn ticks_pass(world: &mut World, id: String, ticks: u64) {
    let pack = world.pack.clone().unwrap();
    let stack_count = read_stacks(&pack, &id).len();
    for _ in 1..ticks {
        commit_intents(world, &pack, Vec::new());
    }
    let left = read_stacks(&pack, &id).len();
    assert_eq!(left, stack_count, "it expired a round early");
    let committed = commit_intents(world, &pack, Vec::new());
    keep_seen_changes(world, committed);
}

#[given(regex = r"^the (\w+) verb applies (\w+) (-?\d+) for (\d+) ticks$")]
fn verb_applies_for_ticks(world: &mut World, verb: String, id: String, add: i64, ticks: u64) {
    add_timed_verb(
        host::find_pack(world),
        &verb,
        "target",
        &[(&id, add)],
        ticks,
    );
}

/// One round with the first verb, `later - 1` empty rounds, then a round with the second.
#[when(regex = r"^rowan is hit by the (\w+) and, (\d+) ticks? later, by the (\w+)$")]
fn rowan_is_hit_later(world: &mut World, first: String, later: u64, second: String) {
    let pack = world.pack.clone().unwrap();
    hit_rowan(world, &[("wren", &first)]);
    for _ in 1..later {
        commit_intents(world, &pack, Vec::new());
    }
    hit_rowan(world, &[("wren", &second)]);
}

#[when(expr = "rowan is soaked by -1 and then soaked again by -1")]
fn rowan_is_soaked_twice(world: &mut World) {
    add_ten_tick_verb(host::find_pack(world), "soak", "target", &[("soaked", -1)]);
    hit_rowan(world, &[("wren", "soak")]);
    hit_rowan(world, &[("wren", "soak")]);
}

#[when(expr = "rowan stands in rain and fog")]
fn rowan_stands_in_the_weather(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    commit_intents(
        world,
        &pack,
        vec![build_intent("weather", "rowan", "weather", None)],
    );
}

#[when(expr = "wren tires rowan and fills them with dread")]
fn wren_torments_rowan(world: &mut World) {
    add_ten_tick_verb(
        host::find_pack(world),
        "torment",
        "target",
        &[("fatigue", -1), ("dread", -1)],
    );
    hit_rowan(world, &[("wren", "torment")]);
}

#[when(expr = "the pack drops fatigue and soaked now modifies rest")]
fn the_pack_moves_soaked(world: &mut World) {
    let text = "schema: modifiers\nmodifiers:\n  - id: soaked\n    meter: rest\n";
    fs::write(host::find_pack(world).join("rules/modifiers.yaml"), text).unwrap();
}

const LUCK_ROW: &str = "  - id: luck
    min: 0
    base_cap: 5
    max: 5
    base: 1
";

#[given(expr = "rowan carries meter \"luck\" and the world carries meter \"tide\"")]
fn rowan_and_the_world_carry(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    let rowan = pack.join("cast/pc-rowan.yaml");
    replace_in_file(
        &rowan,
        "meters:
",
        &format!(
            "meters:
{LUCK_ROW}"
        ),
    );
    let tide = "  - id: tide
    min: 0
    base_cap: 9
    max: 9
    base: 4
";
    let text = format!(
        "schema: meters
meters:
{tide}"
    );
    fs::write(pack.join("world/meters.yaml"), text).unwrap();
    support::edit_save(&pack, |now| {
        support::put_meter(now, &entity::Id::Actor("rowan".into()), "luck", 1);
        support::put_meter(now, &entity::Id::World, "tide", 4);
    });
}

#[when(expr = "the pack drops luck and tide")]
fn the_pack_drops_luck_and_tide(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    replace_in_file(&pack.join("cast/pc-rowan.yaml"), LUCK_ROW, "");
    fs::remove_file(pack.join("world/meters.yaml")).unwrap();
}

#[when(expr = "spook check reports rowan holds {word}")]
async fn check_reports_rowan_holds(world: &mut World, id: String) {
    run_check(world).await;
    assert_refused(world, &[&format!("actor 'rowan' holds modifier '{id}'")]);
}

#[when(expr = "spook check reports the world lists meter {word}")]
async fn check_reports_the_world_lists(world: &mut World, id: String) {
    run_check(world).await;
    assert_refused(world, &[&format!("the world lists meter '{id}'")]);
}

#[then(regex = r"^rowan has (\d+) stacks? of (\w+) and (\w+) is (\d+) lower$")]
fn rowan_has_stacks_and_lower(world: &mut World, count: usize, id: String, meter: String, by: i64) {
    assert_eq!(read_stacks(host::find_pack(world), &id).len(), count);
    assert_eq!(read_meter_drop(host::find_pack(world), &meter), by);
}

#[then(regex = r"^rowan has \d+ stacks of (\w+) of (-?\d+(?:, -?\d+)* and -?\d+)$")]
fn rowan_has_these_stacks(world: &mut World, id: String, list: String) {
    assert_eq!(
        read_stacks(host::find_pack(world), &id),
        parse_numbers(&list)
    );
}

#[then(regex = r"^rowan still has (\d+) stacks of (-?\d+) and vigor is (\d+) lower$")]
fn rowan_still_has_fatigue(world: &mut World, count: usize, add: i64, by: i64) {
    assert_eq!(
        read_stacks(host::find_pack(world), "fatigue"),
        vec![add; count]
    );
    assert_eq!(read_meter_drop(host::find_pack(world), "vigor"), by);
}

#[then(regex = r"^(\w+) is (\d+) lower(?:, not \d+)?$")]
fn meter_is_lower(world: &mut World, meter: String, by: i64) {
    assert_eq!(read_meter_drop(host::find_pack(world), &meter), by);
}

#[then(regex = r"^the (\w+) has (\d+) ticks left(?:, .*)?$")]
fn modifier_has_ticks_left(world: &mut World, id: String, ticks: u64) {
    assert_eq!(count_ticks_left(host::find_pack(world), &id), ticks);
}

#[then(regex = r"^(\w+) has (\d+) ticks left after the second soaking$")]
fn modifier_left_after_the_second(world: &mut World, id: String, ticks: u64) {
    assert_eq!(count_ticks_left(host::find_pack(world), &id), ticks);
}

#[then(expr = "rowan has no fatigue and vigor is back")]
fn rowan_has_no_fatigue(world: &mut World) {
    assert_eq!(read_held(host::find_pack(world), "fatigue"), None);
    assert_eq!(read_meter_drop(host::find_pack(world), "vigor"), 0);
    let rowan = entity::Id::Actor("rowan".into());
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let vigor = support::read_meter_value(&defs, &now, &rowan, "vigor");
    assert_eq!(vigor, Ok(20));
}

#[then(expr = "rowan has neither fatigue nor soaked")]
fn rowan_has_neither(world: &mut World) {
    let now = replay_world(host::find_pack(world));
    let rowan = entity::Id::Actor("rowan".into());
    assert!(now.reader().get::<Modifier>(&rowan).iter().next().is_none());
}

#[then(expr = "rowan has no luck and the world has no tide")]
fn neither_keeps_the_dropped_meter(world: &mut World) {
    let now = replay_world(host::find_pack(world));
    let rowan = entity::Id::Actor("rowan".into());
    let meters = now.reader().get::<Meter>(&rowan);
    assert!(!meters.contains("luck"));
    assert!(meters.contains("vigor"));
    let world_meters = now.reader().get::<Meter>(&entity::Id::World);
    assert!(!world_meters.contains("tide"));
}

#[then(expr = "rowan's change line shows fatigue and not dread")]
fn rowan_sees_fatigue_only(world: &mut World) {
    let seen = list_seen(world, "rowan");
    assert!(
        seen.contains(&"actor_modifier rowan fatigue".to_string()),
        "{seen:?}"
    );
    assert!(
        !seen.contains(&"actor_modifier rowan dread".to_string()),
        "{seen:?}"
    );
    assert!(world
        .summary
        .contains(&"actor_modifier rowan dread".to_string()));
}

#[then(expr = "wren's change line shows neither")]
fn wren_sees_neither(world: &mut World) {
    let seen = list_seen(world, "wren");
    assert!(
        seen.iter().all(|key| !key.starts_with("actor_modifier ")),
        "{seen:?}"
    );
}

#[given(
    expr = "{string} modifies vigor, and rowan holds one stack of fatigue of -2 over a stored vigor of {int}"
)]
fn fatigue_over_stored_vigor(world: &mut World, id: String, base: i64) {
    add_modifier(host::find_pack(world), &id, "vigor", "    max_stacks: 4\n");
    store_vigor(world, base);
    hold(host::find_pack(world), &id, vec![-2], 10);
}

#[given(expr = "rowan's stored vigor is {int}")]
fn store_vigor(world: &mut World, base: i64) {
    let defs = support::load_defs(host::find_pack(world));
    support::edit_save(host::find_pack(world), |now| {
        support::edit_meter(&defs, now, "rowan", "vigor", |vigor| {
            *vigor = Meter { base, offset: 0 }
        });
    });
}

/// The id of the flag that story strain's rule on vigor crossing `direction` `bound` sets.
fn build_vigor_flag_id(direction: &str, bound: i64) -> String {
    format!("{direction}_{bound}")
}

/// Add a change rule to story strain that sets its own flag when vigor crosses `direction`
/// `bound`.
#[given(regex = r"^a change rule waits for vigor (below|above) (\d+)$")]
fn add_vigor_watch(world: &mut World, direction: String, bound: i64) {
    let pack = world.pack.clone().unwrap();
    fs::create_dir_all(pack.join("story")).unwrap();
    let strain_file = pack.join("story/strain.yaml");
    let mut text = fs::read_to_string(&strain_file)
        .unwrap_or_else(|_| "schema: story\nid: strain\nrules:\n".into());
    let crosses_op = if direction == "below" { "<" } else { ">" };
    let flag_id = build_vigor_flag_id(&direction, bound);
    text.push_str(&format!(
        "  - id: {flag_id}
    when:
      change:
        meter: vigor
        crosses: \"{crosses_op}{bound}\"
    do:
      - flag:
          of: story:strain
          id: {flag_id}
          value: true
"
    ));
    fs::write(strain_file, text).unwrap();
    match_save_to_pack(&pack);
}

#[when(expr = "rowan plays a verb that costs 1 vigor")]
fn rowan_pays_one_vigor(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    add_verb(
        &pack,
        "\n  - id: brace\n    when:\n      verb: brace\n    cost:\n      meters:\n        vigor: 1\n    do: []\n",
    );
    match_save_to_pack(&pack);
    let committed = commit_intents(
        world,
        &pack,
        vec![build_intent("brace", "rowan", "brace", None)],
    );
    keep_seen_changes(world, committed);
}

fn is_strained(pack: &Path, flag_id: &str) -> bool {
    let strain = entity::Id::Story("strain".into());
    replay_world(pack)
        .reader()
        .get::<component::Flag>(&strain)
        .contains(flag_id)
}

#[then(expr = "rowan reads vigor go from {int} to {int}, and the GM sees it change")]
fn rowan_reads_vigor_change(world: &mut World, before: i64, after: i64) {
    let expected = (Some(before), Some(after));
    assert_eq!(world.vigor_change, Some(expected), "rowan's reported vigor");
    let key = "actor_meter rowan vigor".to_string();
    assert!(world.summary.contains(&key), "{:?}", world.summary);
}

#[then(regex = r"^a change rule that waits for vigor (below|above) (\d+) fires$")]
fn the_vigor_rule_fires(world: &mut World, direction: String, bound: i64) {
    let flag_id = build_vigor_flag_id(&direction, bound);
    assert!(
        is_strained(host::find_pack(world), &flag_id),
        "the rule {flag_id} did not fire"
    );
}
