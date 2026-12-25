use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use serde_json::Value;
use spookery_engine::testing::roll;

use crate::support::{edit_meter, load_defs, put_items, put_meter, PackDefs};
use spookery_engine::{
    self as engine, component, ecs, entity, Note, Presence, Reason, RecipientText, Save,
};

use super::host;
use super::save::open;
use crate::support::{
    self, append, copy_pack, edit_save, match_save_to_pack, read_position_text, replay_world,
    run_spook,
};
use crate::World;

const UNSET_FLAG: &str = "flag: { of: world, id: crowbar_found, is: true }";
const IN_YARD: &str = "at: { subject: self, place: gate_yard }";

/// The yard's `pry` needs the world flag `crowbar_found`, which nothing sets.
#[given(expr = "a docks session where the yard's pry needs a world flag nobody set")]
fn the_yards_pry_needs_an_unset_flag(world: &mut World) {
    add_yard_pry(world, "unset-flag-pry", UNSET_FLAG);
}

/// `condition` joins being in the yard and the unset world flag `crowbar_found` with
/// `all`, `any` or `not`. Harbormouse starts in the yard.
#[given(expr = "a docks session where the yard's pry needs {string}")]
fn the_yards_pry_needs(world: &mut World, condition: String) {
    let condition_yaml = match condition.as_str() {
        "all of being in the yard and the unset flag" => {
            format!("all:\n          - {IN_YARD}\n          - {UNSET_FLAG}")
        }
        "any of being in the yard and the unset flag" => {
            format!("any:\n          - {IN_YARD}\n          - {UNSET_FLAG}")
        }
        "not the unset flag" => format!("not:\n          {UNSET_FLAG}"),
        "not being in the yard" => format!("not:\n          {IN_YARD}"),
        other => panic!("unknown pry condition {other}"),
    };
    add_yard_pry(world, "combined-if-pry", &condition_yaml);
}

/// Adds a `pry` verb to the gate yard whose `if` is the one `condition_yaml`.
fn add_yard_pry(world: &mut World, label: &str, condition_yaml: &str) {
    let pack = copy_pack("docks", label);
    let yard_path = pack.join("world/places/gate_yard.yaml");
    let text = fs::read_to_string(&yard_path).unwrap_or_else(|err| panic!("read yard: {err}"));
    let pry = format!(
        "rules:\n  - id: pry\n    when: {{ verb: pry }}\n    if:\n      - {condition_yaml}\n    do: []\n"
    );
    let next = text.replacen("rules:\n", &pry, 1);
    assert_ne!(text, next, "pry was not added");
    fs::write(&yard_path, next).unwrap_or_else(|err| panic!("write yard: {err}"));
    edit_save(&pack, |_| {});
    world.pack = Some(pack);
}

#[given(expr = "a save from older rules")]
fn a_save_from_an_older_revision(world: &mut World) {
    let rev = spookery_engine::testing::RULES_REV;
    let pack = crate::support::copy_pack("docks", "rules-rev");
    let path = pack.join("state/save.yaml");
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read save: {err}"));
    let stamped = text.replacen(
        &format!("rules_rev: {rev}\n"),
        &format!("rules_rev: {}\n", rev - 1),
        1,
    );
    assert_ne!(stamped, text, "save did not carry rules_rev {rev}\n{text}");
    fs::write(&path, stamped).unwrap_or_else(|err| panic!("write save: {err}"));
    world.pack = Some(pack);
}

#[when(expr = "spook run or spook verify opens it")]
async fn spook_run_or_spook_verify_opens_it(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let arg = pack.to_str().unwrap();
    let (run_status, run_stdout, run_stderr) =
        run_spook(&["run", arg, "--addr", "127.0.0.1:0"]).await;
    let (verify_status, verify_stdout, verify_stderr) = run_spook(&["verify", arg]).await;
    world.exit_code = if run_status.code() == Some(1) && verify_status.code() == Some(1) {
        Some(1)
    } else {
        None
    };
    world.stdout = format!("run:\n{run_stdout}\nverify:\n{verify_stdout}");
    world.stderr = format!("run:\n{run_stderr}\nverify:\n{verify_stderr}");
}

#[then(expr = "it refuses with RULES_REV_MISMATCH and says to start a fresh save")]
fn it_refuses_with_a_rev_mismatch_and_says_to_start_a_fresh_save(world: &mut World) {
    assert_eq!(world.exit_code, Some(1), "{}", world.stderr);
    let rest = world
        .stderr
        .strip_prefix("run:\n")
        .unwrap_or_else(|| panic!("missing run stderr\n{}", world.stderr));
    let (run_err, verify_err) = rest
        .split_once("\nverify:\n")
        .unwrap_or_else(|| panic!("missing verify stderr\n{}", world.stderr));
    for (command, err) in [("spook run", run_err), ("spook verify", verify_err)] {
        assert!(
            err.contains("RULES_REV_MISMATCH"),
            "{command} did not refuse with RULES_REV_MISMATCH\n{err}"
        );
        assert!(
            err.contains("start a fresh save"),
            "{command} did not say to start a fresh save\n{err}"
        );
    }
}

#[given(expr = "a recorded round that verification plays differently")]
async fn a_recorded_round_that_verification_plays_differently(world: &mut World) {
    let pack = crate::support::copy_pack("docks", "rules-diverge");
    world.pack = Some(pack.clone());
    host::run(world, &["round", pack.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(0), "{}", world.stderr);
    spookery_engine::testing::journal::change_what_round_showed(&pack, 1);
    world.expected_stderr = "round 1".to_string();
}

#[then(expr = "spook round says once that verification failed at round {int}")]
fn spook_round_says_verification_failed(world: &mut World, round_index: u64) {
    let round = format!(" round {round_index}: what it showed differed");
    let said = (world.stdout.lines()).filter(|line| {
        line.starts_with("verification failed: state_rev ") && line.contains(&round)
    });
    assert_eq!(said.count(), 1, "{}", world.stdout);
}

/// Opens the pack and plays no round, so only the verification the open runs can find it.
#[then(expr = "opening the pack keeps that verification failed at round {int}")]
fn opening_the_pack_keeps_that_verification_failed(world: &mut World, round_index: u64) {
    let session = spookery_engine::testing::resume(host::find_pack(world));
    let divergence = session.divergence().map(ToString::to_string);
    let round = format!(" round {round_index}: what it showed differed");
    assert!(
        divergence
            .as_ref()
            .is_some_and(|divergence| divergence.contains(&round)),
        "{divergence:?}"
    );
}

#[then(expr = "spook verify names the round and that what it showed differed")]
async fn spook_verify_names_the_round_and_what_it_showed(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["verify", pack.to_str().unwrap()]).await;
    assert_eq!(world.exit_code, Some(1), "{}", world.stderr);
    assert!(
        world.stderr.contains(world.expected_stderr.trim()),
        "missing {}\n{}",
        world.expected_stderr,
        world.stderr
    );
    assert!(
        world.stderr.contains("what it showed differed"),
        "{}",
        world.stderr
    );
    assert!(world.stderr.contains("recorded "), "{}", world.stderr);
    assert!(world.stderr.contains("replayed "), "{}", world.stderr);
}

#[given(expr = "a place rule \"bell\" in docks_shop and a story rule \"bell\"")]
fn a_place_rule_and_a_story_rule(world: &mut World) {
    let pack = copy_pack("docks", "rules-ids");
    append(
        &pack.join("world/places/docks_shop.yaml"),
        "\
rules:
  - id: bell
    when:
      verb: bell
    do: []
",
    );
    write(
        &pack.join("world/items/tonic.yaml"),
        "\
schema: item
id: tonic
name: Tonic
tags: []
rules:
  - id: use
    when:
      verb: use
    do: []
examine_text: A small bottle.
",
    );
    write(
        &pack.join("story/smuggler.yaml"),
        "\
schema: story
id: smuggler
rules:
  - id: bell
    when:
      verb: bell
    do: []
",
    );
    edit_save(&pack, |_| {});
    world.pack = Some(pack);
}

#[then(expr = "spook check --rules lists place:docks_shop\\/bell and story:smuggler\\/bell")]
async fn check_lists_both_bells(world: &mut World) {
    run(world, &["check", "--rules"]).await;
    assert_eq!(
        world.exit_code,
        Some(0),
        "{}\n{}",
        world.stdout,
        world.stderr
    );
    let lines: Vec<&str> = world.stdout.lines().collect();
    let at = |id: &str| {
        lines
            .iter()
            .position(|line| *line == id)
            .unwrap_or_else(|| panic!("missing {id}\n{}", world.stdout))
    };
    let verb = at("verb:wait");
    let place = at("place:docks_shop/bell");
    let item = at("item:tonic/use");
    let cast = at("cast:mira/leave_door_note");
    let story = at("story:smuggler/bell");
    assert!(
        verb < place && place < item && item < cast && cast < story,
        "{lines:?}"
    );
}

#[given(expr = "verb:travel and place:ferry_dock\\/travel")]
fn verb_travel_and_the_ferry_rule(world: &mut World) {
    let pack = copy_pack("docks", "rules-ferry");
    write(
        &pack.join("world/places/ferry_dock.yaml"),
        "\
schema: place
id: ferry_dock
name: Ferry Dock
scene: placeholder.glb
rules:
  - id: travel
    when:
      verb: travel
      target: place
    do:
      - flag:
          of: self
          id: took_the_ferry
          value: true
description: The ferry waits at the dock.
",
    );
    edit_save(&pack, |now| {
        now.get_mut::<component::Position>(&entity::Id::Actor("rowan".into()))
            .set("ferry_dock")
            .unwrap();
    });
    world.pack = Some(pack);
}

#[when(expr = "a PC at ferry_dock travels")]
fn a_pc_at_ferry_dock_travels(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    let mut session = open(&pack);
    let one_human = Presence {
        players: 1,
        actors_present: Vec::new(),
    };
    session
        .queue_player_verb(&one_human, &"rowan".into(), "travel", Some("ferry_dock"))
        .unwrap_or_else(|err| panic!("travel {}", err.code.as_str()));
    session
        .commit_then_fast_forward(
            &one_human,
            spookery_engine::testing::DOCKS_LAST_ROUND_UNIX_SECS,
        )
        .unwrap_or_else(|err| panic!("travel {err}"));
}

#[then(expr = "place:ferry_dock\\/travel runs and verb:travel does not")]
fn the_ferry_rule_runs(world: &mut World) {
    let now = replay_world(world.pack.as_ref().unwrap());
    assert_eq!(
        read_position_text(&now, "rowan"),
        "ferry_dock",
        "verb:travel moved the PC"
    );
    let flags = support::read_flags(&now, "rowan");
    assert!(
        flags.iter().any(|flag| flag == "took_the_ferry"),
        "ferry flag missing: {flags:?}"
    );
}

#[given(expr = "cast:briar\\/restock with cycle day 360..540 and players == 0")]
fn briar_restocks_before_the_shop_opens(world: &mut World) {
    let pack = copy_pack("docks", "rules-briar");
    write_briar(&pack, "day", 360, 540);
    world.pack = Some(pack);
}

/// Set cycle `cycle_id` to `length` ticks, adding it beside the docks `day` when it is new.
#[given(expr = "world\\/world.yaml sets cycle {word} to {int}")]
fn world_file_sets_cycle(world: &mut World, cycle_id: String, length: u64) {
    let pack = copy_pack("docks", "rules-cycle");
    let world_file = pack.join("world/world.yaml");
    let (old, new) = match cycle_id.as_str() {
        "day" => ("  day: 1440\n".to_string(), format!("  day: {length}\n")),
        _ => (
            "cycles:\n".to_string(),
            format!("cycles:\n  {cycle_id}: {length}\n"),
        ),
    };
    super::pack_copy::replace_in_file(&world_file, &old, &new);
    world.pack = Some(pack);
}

#[given(expr = "briar restocks on cycle {word} from {int} to {int}")]
fn briar_restocks_on_cycle(world: &mut World, cycle_id: String, from: u64, to: u64) {
    write_briar(host::find_pack(world), &cycle_id, from, to);
}

fn write_briar(pack: &Path, cycle: &str, from: u64, to: u64) {
    write(
        &pack.join("cast/briar.yaml"),
        &format!(
            "\
schema: cast
id: briar
control_type: npc
place: gate_yard
name: Briar
idle:
  eligible: true
rules:
  - id: restock
    when: habit
    if:
      - cycle:
          id: {cycle}
          from: {from}
          to: {to}
      - players:
          op: \"==\"
          value: 0
    do:
      - item:
          of: place:docks_shop
          id: lamp_oil
          add: 4
examine_text: Briar tops up the oil before the shop opens.
"
        ),
    );
}

/// The round starts one idle round's ticks before `tick`. Mira has used her idle acts, so
/// only briar can restock.
#[when(expr = "an empty round lands at tick {int} with briar in the shop")]
fn an_empty_round_lands_at(world: &mut World, tick: u64) {
    let pack = world.pack.clone().unwrap();
    let defs = load_defs(&pack);
    edit_save(&pack, |now| {
        now.set_world_time(tick - 60);
        stop_mira_door_note(&defs, now);
        let mira = &entity::Id::Actor("mira".into());
        let briar = &entity::Id::Actor("briar".into());
        now.get_mut::<component::Position>(briar)
            .set("docks_shop")
            .unwrap();
        count_acts(now, mira, 3, 0);
    });
    spookery_engine::testing::commit_empty_round(&pack);
}

/// Set Mira's `shop_day` base to 0, so her `leave_door_note` habit cannot run.
fn stop_mira_door_note(defs: &PackDefs, now: &mut ecs::Writer<'_, Save>) {
    edit_meter(defs, now, "mira", "shop_day", |shop_day| shop_day.base = 0);
}

/// Count `act_count` acts for the actor in the act window of a session with `player_count`
/// players.
fn count_acts(
    now: &mut ecs::Writer<'_, Save>,
    actor_id: &entity::Id,
    act_count: u32,
    player_count: u32,
) {
    for _ in 0..act_count {
        now.get_mut::<component::Act>(actor_id)
            .count(0, player_count)
            .unwrap();
    }
}

/// Count acts for the actor until its `idle` or `live` act window is full.
fn fill_act_window(now: &mut ecs::Writer<'_, Save>, actor_id: &entity::Id, window: &str) {
    match window {
        "idle" => count_acts(now, actor_id, 3, 0),
        "live" => count_acts(now, actor_id, 6, 1),
        _ => panic!("no {window} act window"),
    }
}

#[then(expr = "docks_shop lamp_oil increases by 4")]
fn lamp_oil_increases_by_4(world: &mut World) {
    let now = replay_world(world.pack.as_ref().unwrap());
    let oil = now
        .reader()
        .get::<component::Item>(&entity::Id::Place("docks_shop".into()))
        .get("lamp_oil")
        .copied();
    assert_eq!(oil, Some(8u32), "world_time {}", now.world_time);
}

/// Fill every actor's `window` act window at `tick`, with Mira's door note habit stopped.
#[given(expr = "every actor has used its {word} acts at tick {int}")]
fn every_actor_used_its_acts(world: &mut World, window: String, tick: u64) {
    let pack = copy_pack("docks", "rules-act-window");
    let defs = load_defs(&pack);
    edit_save(&pack, |now| {
        now.set_world_time(tick);
        stop_mira_door_note(&defs, now);
        let actors = now.reader().query::<&component::ControlType>();
        let actor_ids: Vec<entity::Id> = actors.iter().map(|(id, _)| id.clone()).collect();
        for actor_id in &actor_ids {
            fill_act_window(now, actor_id, &window);
        }
    });
    world.pack = Some(pack);
}

/// Count `act_count` live acts for Mira at `tick`, with her door note habit stopped.
#[given(expr = "mira has used {int} live acts at tick {int}")]
fn mira_used_live_acts(world: &mut World, act_count: u32, tick: u64) {
    let pack = copy_pack("docks", "rules-live-cap");
    let defs = load_defs(&pack);
    edit_save(&pack, |now| {
        now.set_world_time(tick);
        stop_mira_door_note(&defs, now);
        count_acts(now, &entity::Id::Actor("mira".into()), act_count, 1);
    });
    world.pack = Some(pack);
}

#[when(expr = "a round with rowan present runs")]
fn a_round_with_rowan_present_runs(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    let rowan = Presence {
        players: 1,
        actors_present: vec!["rowan".into()],
    };
    let mut session = open(&pack);
    session
        .commit_round(&rowan)
        .unwrap_or_else(|err| panic!("round with rowan present: {}", err.as_str()));
}

#[then(expr = "the round ends at tick {int} and every actor's {word} acts this window are {int}")]
fn every_actor_has_window_acts(world: &mut World, tick: u64, window: String, act_count: u32) {
    let now = replay_world(world.pack.as_ref().unwrap());
    assert_eq!(now.world_time, tick);
    let reader = now.reader();
    let actors = reader.query::<&component::ControlType>();
    for (id, _) in actors.iter() {
        let act = reader.get::<component::Act>(id).get();
        let window_acts = match window.as_str() {
            "idle" => act.idle_acts_this_window,
            "live" => act.live_acts_this_window,
            _ => panic!("no {window} act window"),
        };
        assert_eq!(window_acts, act_count, "{id}");
    }
}

#[then(expr = "docks_shop holds {int} lamp_oil")]
fn docks_shop_holds_lamp_oil(world: &mut World, count: u32) {
    let now = replay_world(world.pack.as_ref().unwrap());
    let shop = entity::Id::Place("docks_shop".into());
    let stock = now.reader().get::<component::Item>(&shop);
    let oil = stock.get("lamp_oil").copied();
    assert_eq!(oil, Some(count), "world_time {}", now.world_time);
}

#[given(expr = "attack targets defense + 10 and briar's defense is 12")]
fn attack_targets_defense(world: &mut World) {
    let pack = copy_pack("docks", "rules-attack");
    append(
        &pack.join("rules/verbs.yaml"),
        r#"
  - id: attack
    when:
      verb: attack
      target: actor
    attempt:
      total: 1d20 + self.might
      success_at: "target.defense + 10"
    success:
      - flag:
          of: target
          id: hit
          value: true
    miss:
      - flag:
          of: target
          id: missed
          value: true
"#,
    );
    let briar = pack.join("cast/briar.yaml");
    let text = fs::read_to_string(&briar).unwrap();
    let next = text.replace(
        "  eligible: true\n",
        "  eligible: true\nmeters:\n  - id: defense\n    min: 0\n    base_cap: 20\n    max: 20\n    base: 12\n",
    );
    assert_ne!(text, next, "briar profile was not found");
    fs::write(&briar, next).unwrap();
    edit_save(&pack, |now| {
        put_meter(now, &entity::Id::Actor("briar".into()), "defense", 12);
        now.get_mut::<component::Act>(&entity::Id::Actor("briar".into()))
            .set_busy(u64::MAX, None)
            .unwrap();
    });
    world.pack = Some(pack);
}

#[when(expr = "harbormouse attacks with a seeded total of 21")]
fn harbormouse_attacks(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    let loaded = replay_world(&pack);
    let face = roll::read_faces(
        &roll::Key {
            seed: loaded.seed.clone(),
            round_index: loaded.round_index + 1,
            rule_id: "verb:attack".to_string(),
            subject_id: Some("harbormouse".into()),
            index: 0,
        },
        0,
        1,
        20,
    )
    .unwrap_or_else(|err| panic!("faces {}", err.as_str()))[0];
    let defs = load_defs(&pack);
    edit_save(&pack, |now| {
        edit_meter(&defs, now, "harbormouse", "might", |might| {
            (might.base, might.offset) = (21 - i64::from(face), 0);
        });
    });
    let mut session = open(&pack);
    let nobody = Presence::default();
    session
        .queue_player_verb(&nobody, &"harbormouse".into(), "attack", Some("briar"))
        .unwrap_or_else(|err| panic!("attack {}", err.code.as_str()));
    let outputs = session
        .commit_then_fast_forward(
            &nobody,
            spookery_engine::testing::DOCKS_LAST_ROUND_UNIX_SECS,
        )
        .unwrap_or_else(|err| panic!("attack {err}"));
    let reports = outputs.into_iter().next().unwrap().reports;
    let rolled = reports.into_iter().find_map(|report| match report {
        engine::roll::Report::Rolled { actor_id, roll } if actor_id == *"harbormouse" => Some(roll),
        _ => None,
    });
    let rolled = rolled.unwrap_or_else(|| panic!("Harbormouse did not roll"));
    assert_eq!(rolled.total, 21, "{rolled:?}");
    world.roll_success_at = rolled.success_at;
    world.roll_outcome = Some(rolled.outcome);
}

#[then(expr = "the attack rolls against success_at {int} and misses")]
fn the_attack_rolls_against_and_misses(world: &mut World, success_at: i64) {
    assert_eq!(world.roll_success_at, success_at);
    assert_eq!(world.roll_outcome, Some(spookery::protocol::Outcome::Miss));
    let now = replay_world(world.pack.as_ref().unwrap());
    let flags = support::read_flags(&now, "briar");
    assert!(flags.iter().any(|flag| flag == "missed"), "{flags:?}");
    assert!(!flags.iter().any(|flag| flag == "hit"), "{flags:?}");
}

#[given(expr = "a verb file where the word bogus appears in earlier text")]
fn bogus_appears_in_earlier_text(world: &mut World) {
    let pack = copy_pack("docks", "rules-bogus");
    append(
        &pack.join("rules/verbs.yaml"),
        r#"
  - id: tale
    when:
      verb: tale
    do:
      - show:
          to: self
          text: the bogus tale
"#,
    );
    world.pack = Some(pack);
}

#[when(expr = "an effect key later in that file is bogus")]
fn an_effect_key_is_bogus(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    append(&pack.join("rules/verbs.yaml"), "      - bogus: true\n");
    match_save_to_pack(&pack);
}

#[then(expr = "spook check reports that key at its own line and column")]
async fn check_reports_the_key(world: &mut World) {
    let text = fs::read_to_string(world.pack.as_ref().unwrap().join("rules/verbs.yaml")).unwrap();
    let (line, column) = find_key(&text, "bogus:");
    let tale_line = text
        .lines()
        .position(|row| row.contains("the bogus tale"))
        .unwrap()
        + 1;
    assert_ne!(line as usize, tale_line);
    run(world, &["check", "--json"]).await;
    assert_eq!(
        world.exit_code,
        Some(1),
        "{}\n{}",
        world.stdout,
        world.stderr
    );
    let items: Vec<Value> = serde_json::from_str(world.stdout.trim())
        .unwrap_or_else(|err| panic!("{err}: {}\n{}", world.stdout, world.stderr));
    let hit = items
        .iter()
        .find(|item| {
            item["message"]
                .as_str()
                .is_some_and(|message| message.contains("unknown 'bogus'"))
        })
        .unwrap_or_else(|| panic!("{}", world.stdout));
    assert_eq!(hit["file"], "rules/verbs.yaml");
    assert_eq!(hit["line"], line);
    assert_eq!(hit["column"], column, "{hit}");
    assert_ne!(hit["line"].as_u64(), Some(tale_line as u64));
}

const SECOND_KEY: &str = "flag: { of: self, key: second_key";

#[given(expr = "a verb whose {word} {word} holds two keys in one line")]
fn two_keys_in_one_line(world: &mut World, field: String, form: String) {
    let pack = copy_pack("docks", "rules-two");
    let (first, second) = match field.as_str() {
        "if" => ("has_item: { subject: self, id: knife }", "is: true }"),
        "do" => ("show: { to: self, text: hi }", "value: true }"),
        other => panic!("no {other} field"),
    };
    let (dash, indent) = if form == "list" {
        ("- ", "  ")
    } else {
        ("", "")
    };
    let rule = format!(
        "\n  - id: both\n    when:\n      verb: both\n    {field}:\n      {dash}{first}\n      {indent}{SECOND_KEY}, {second}\n"
    );
    append(&pack.join("rules/verbs.yaml"), &rule);
    match_save_to_pack(&pack);
    world.pack = Some(pack);
}

#[then(expr = "spook check reports two keys in one condition or effect at the second key")]
async fn check_reports_two_keys(world: &mut World) {
    let text = fs::read_to_string(world.pack.as_ref().unwrap().join("rules/verbs.yaml")).unwrap();
    let (line, _) = find_key(&text, SECOND_KEY);
    run(world, &["check"]).await;
    assert_eq!(
        world.exit_code,
        Some(1),
        "{}\n{}",
        world.stdout,
        world.stderr
    );
    let want = format!(
        "rules/verbs.yaml:{line}: two keys in one condition or effect; give each condition or effect its own dash; combine conditions with all:, any: or not: (SCHEMA)"
    );
    assert!(world.stderr.contains(&want), "{}", world.stderr);
}

#[given(expr = "steady costs 5 vigor and the sitter has 1")]
fn steady_costs_five_vigor(world: &mut World) {
    let pack = copy_pack("docks", "rules-cost");
    append(
        &pack.join("rules/verbs.yaml"),
        r#"
  - id: steady
    when:
      verb: steady
    cost:
      meters:
        vigor: 5
    do: []
"#,
    );
    let defs = load_defs(&pack);
    edit_save(&pack, |now| {
        edit_meter(&defs, now, "rowan", "vigor", |vigor| {
            (vigor.base, vigor.offset) = (1, 0)
        });
    });
    world.pack = Some(pack);
}

#[when(expr = "the claimed PC plays steady")]
fn the_claimed_pc_plays_steady(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    let mut session = open(&pack);
    let played = session.queue_player_verb(&Presence::default(), &"rowan".into(), "steady", None);
    world.queue_result = match played {
        Err(err) => format!("{} {}", err.code.as_str(), err.detail.unwrap_or_default()),
        Ok(_) => "queued".to_string(),
    };
}

#[then(expr = "the refusal is CANT_AFFORD naming vigor and world_time stays 1080")]
fn the_refusal_is_cant_afford(world: &mut World) {
    assert_eq!(
        world.queue_result,
        format!("{} vigor", Reason::CantAfford.as_str())
    );
    let now = replay_world(world.pack.as_ref().unwrap());
    assert_eq!(now.world_time, 1080);
    assert_eq!(now.round_index, 0);
}

#[given(
    expr = "a habit cast:mira\\/leave_door_note and a place rule place:docks_street\\/travel while the PC stays in the shop"
)]
fn a_far_place_rule_while_the_pc_stays(world: &mut World) {
    let pack = copy_pack("docks", "rules-full-id");
    append(
        &pack.join("world/places/docks_street.yaml"),
        "\
rules:
  - id: travel
    when:
      verb: travel
      target: place
    do:
      - flag:
          of: self
          id: took_the_street
          value: true
",
    );
    edit_save(&pack, |_| {});
    let now = replay_world(&pack);
    assert_eq!(read_position_text(&now, "rowan"), "docks_shop");
    world.pack = Some(pack);
}

#[when(expr = "a PC is gated on those full ids")]
fn a_pc_is_gated_on_those_full_ids(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    let mut session = open(&pack);
    let mut codes = Vec::new();
    for verb_id in ["cast:mira/leave_door_note", "place:docks_street/travel"] {
        match session.queue_player_verb(&Presence::default(), &"rowan".into(), verb_id, None) {
            Err(miss) if miss.code == Reason::NotInSpec => {
                codes.push(miss.code.as_str());
            }
            other => panic!("{verb_id}: {other:?}"),
        }
    }
    world.refusals = codes.join(" ");
}

#[then(expr = "both are refused with NOT_IN_SPEC and the save is unchanged")]
fn both_full_ids_are_refused(world: &mut World) {
    assert_eq!(
        world.refusals,
        format!(
            "{} {}",
            Reason::NotInSpec.as_str(),
            Reason::NotInSpec.as_str()
        )
    );
    let now = replay_world(world.pack.as_ref().unwrap());
    assert_eq!(read_position_text(&now, "rowan"), "docks_shop");
    assert_eq!(now.world_time, 1080);
    assert_eq!(now.round_index, 0);
    let notes = now.reader().get::<Note>(&entity::Id::World);
    assert!(
        !notes.contains("note_mira_door"),
        "the habit note was stored"
    );
    assert!(
        !now.reader()
            .get::<component::Flag>(&entity::Id::Actor("rowan".into()))
            .contains("took_the_street"),
        "the far place rule ran"
    );
}

#[given(expr = "use on tonic targets an item and the shared use takes no target")]
fn use_on_tonic_targets_an_item(world: &mut World) {
    let pack = copy_pack("docks", "rules-owned");
    write(
        &pack.join("world/items/tonic.yaml"),
        "\
schema: item
id: tonic
name: Tonic
tags: []
rules:
  - id: use
    when:
      verb: use
      target: item
    do: []
examine_text: A small bottle.
",
    );
    append(
        &pack.join("rules/verbs.yaml"),
        "
  - id: use
    when:
      verb: use
    do: []
",
    );
    edit_save(&pack, |now| {
        put_items(now, &entity::Id::Actor("rowan".into()), "tonic", 1);
    });
    world.pack = Some(pack);
}

#[when(expr = "the claimed PC queues use tonic")]
fn the_claimed_pc_queues_use_tonic(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    let mut session = open(&pack);
    let played =
        session.queue_player_verb(&Presence::default(), &"rowan".into(), "use", Some("tonic"));
    world.queue_result = match played {
        Ok((queued, _)) => {
            let intent = session
                .queued_intents()
                .iter()
                .find(|intent| intent.id == queued.id)
                .unwrap();
            format!("{:?} {}", intent.target, intent.verb_id)
        }
        Err(err) => err.code.as_str().to_string(),
    };
}

#[then(expr = "the queued target is that item and the save is unchanged")]
fn the_queued_target_is_that_item(world: &mut World) {
    assert_eq!(world.queue_result, "Item(\"tonic\") use");
    let now = replay_world(world.pack.as_ref().unwrap());
    assert_eq!(read_position_text(&now, "rowan"), "docks_shop");
    assert_eq!(now.world_time, 1080);
    assert_eq!(now.round_index, 0);
}

#[given(expr = "a verb with a time cost and a nested attempt")]
fn a_verb_with_time_and_a_nested_attempt(world: &mut World) {
    let pack = copy_pack("docks", "rules-unused");
    append(
        &pack.join("rules/verbs.yaml"),
        r#"
  - id: linger
    when:
      verb: linger
    cost:
      ticks: 10
    do:
      - attempt:
          total: 2d6 + self.vigor
          success_at: 2
          success:
            - meter:
                of: self
                id: vigor
                add: 1
"#,
    );
    edit_save(&pack, |_| {});
    world.pack = Some(pack);
}

#[then(expr = "spook check is quiet about the time and the nested attempt")]
async fn check_is_quiet_about_time_and_the_nested_attempt(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    open(&pack);
    run(world, &["check"]).await;
    assert_eq!(
        world.exit_code,
        Some(0),
        "{}\n{}",
        world.stdout,
        world.stderr
    );
    assert!(!world.stderr.contains("cost time"), "{}", world.stderr);
    assert!(!world.stderr.contains("nested attempt"), "{}", world.stderr);
}

#[given(
    expr = "briar's cast file holds a verb \"ask\" that targets an actor and sets the world flag passage, and Mira's door note is not due"
)]
fn briar_holds_ask_with_miras_note_not_due(world: &mut World) {
    let pack = copy_pack("docks", "rules-scoped-here");
    let defs = load_defs(&pack);
    edit_save(&pack, |now| {
        edit_meter(&defs, now, "mira", "shop_day", |shop_day| shop_day.base = 0);
    });
    world.pack = Some(pack);
}

#[given(
    expr = "briar's ask then leaves the memory {string} with its target and {string} with the actor who plays it"
)]
fn briars_ask_leaves_two_memories(world: &mut World, target_text: String, self_text: String) {
    let pack = host::find_pack(world);
    let effects = format!(
        "      - memory: {{ to: target, text: {target_text} }}
      - memory: {{ to: self, text: {self_text} }}
"
    );
    append(&pack.join("cast/briar.yaml"), &effects);
    match_save_to_pack(pack);
}

#[given(
    expr = "briar's cast file holds a verb \"ask\" that targets an actor, and the save puts briar in the lane"
)]
fn briar_holds_ask_in_the_lane(world: &mut World) {
    let pack = copy_pack("docks", "rules-scoped-gone");
    edit_save(&pack, |now| {
        now.get_mut::<component::Position>(&entity::Id::Actor("briar".into()))
            .set("mill_lane")
            .unwrap();
    });
    world.pack = Some(pack);
}

#[when(regex = r"^harbormouse, in the yard with briar, plays (.+)$")]
fn harbormouse_in_the_yard_plays(world: &mut World, line: String) {
    let now = replay_world(world.pack.as_ref().unwrap());
    for actor in ["harbormouse", "briar"] {
        assert_eq!(read_position_text(&now, actor), "gate_yard");
    }
    commit_harbormouse_line(world, &line);
}

#[when(regex = r"^harbormouse, alone in the yard, plays (.+)$")]
fn harbormouse_alone_plays(world: &mut World, line: String) {
    let now = replay_world(world.pack.as_ref().unwrap());
    let actors = now.reader().query::<&component::Position>();
    let yard = actors
        .iter()
        .filter(|(_, position)| position.get() == Some(&"gate_yard".into()));
    assert_eq!(
        yard.map(|(id, _)| id.to_string()).collect::<Vec<_>>(),
        ["harbormouse"]
    );
    commit_harbormouse_line(world, &line);
}

#[then(expr = "the verb is refused NOT_IN_SPEC before the round and the save is unchanged")]
fn the_verb_is_refused_before_the_round(world: &mut World) {
    assert_eq!(world.refusals, Reason::NotInSpec.as_str());
    let pack = world.pack.as_ref().unwrap();
    assert_eq!(
        support::read_files(pack),
        world.pack_files_before,
        "the ask wrote the pack"
    );
}

/// Harbormouse plays `line` claimed, keeping the pack's bytes from after it opens. A queued line
/// commits its round and keeps the texts it showed, else `refusals` holds the refusal code.
fn commit_harbormouse_line(world: &mut World, line: &str) {
    let pack = world.pack.clone().unwrap();
    let (verb, target) = support::split_verb_and_target(line);
    let (presence, mut session) = (build_harbormouse_presence(), open(&pack));
    world.pack_files_before = support::read_files(&pack);
    if let Err(refusal) = session.queue_player_verb(&presence, &"harbormouse".into(), verb, target)
    {
        world.refusals = refusal.code.as_str().to_string();
        return;
    }
    let output = session
        .commit_round(&presence)
        .unwrap_or_else(|err| panic!("{line}: {err}"));
    let texts = output.texts.into_iter();
    world.shown_texts = texts
        .map(|RecipientText { actor_id, text }| (actor_id.into(), text))
        .collect();
}

fn build_harbormouse_presence() -> Presence {
    Presence {
        players: 1,
        actors_present: vec!["harbormouse".into()],
    }
}

async fn run(world: &mut World, args: &[&str]) {
    let pack = crate::support::build_pack_arg(world.pack.as_ref().unwrap());
    let mut full = Vec::with_capacity(args.len() + 1);
    full.extend_from_slice(args);
    full.push(pack.as_str());
    host::run(world, &full).await;
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

fn find_key(text: &str, key: &str) -> (u64, u64) {
    for (index, line) in text.lines().enumerate() {
        if let Some(column) = line.find(key) {
            return ((index + 1) as u64, (column + 1) as u64);
        }
    }
    panic!("missing {key}");
}
