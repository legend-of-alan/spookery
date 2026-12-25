//! Habits by world time and presence, catch-up rounds that run them while nobody plays, and the
//! debt rule that waits for a player who holds a claim.

use cucumber::{given, then, when};

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use spookery_engine::testing::{
    self as support, add_actor, commit_empty_round, match_save_to_pack, read_act, replay_world,
    resume, write_save,
};
use spookery_engine::{component, ecs, emit_save, entity, loader, Note, Save, Source};

use super::pack_copy::write_text;
use super::rounds::{build_intent, count_lamp_oil, run_queued};
use crate::{build_rowan_presence, World, Writer};

fn build_door_note() -> Note {
    Note {
        to_ids: BTreeSet::from(["rowan".into()]),
        place_id: Some("docks_shop".into()),
        text: "Back at dusk. Oil on the shelf.".to_string(),
    }
}

/// Leave Mira's door note, as her habit would.
fn leave_door_note(writer: &mut ecs::Writer<'_, Save>) {
    let left = writer
        .get_mut::<Note>(&entity::Id::World)
        .leave("note_mira_door", build_door_note());
    left.unwrap();
}

/// The ids of the notes left in the world, in order.
fn list_note_ids(ecs_world: &ecs::World<Save>) -> Vec<&str> {
    let notes = ecs_world.reader().get::<Note>(&entity::Id::World);
    notes.iter().map(|(id, _)| id).collect()
}

/// The door note left in the scenario's pack.
fn read_door_note(world: &World) -> Note {
    let ecs_world = replay_world(world.pack());
    let notes = ecs_world.reader().get::<Note>(&entity::Id::World);
    notes.get("note_mira_door").expect("the door note").clone()
}

fn queue_gm_intent(
    session: &mut spookery_engine::Session,
    intent_id: &str,
    actor_id: &str,
    verb_id: &str,
) {
    session
        .queue_gm_intent(
            &spookery_engine::Presence::default(),
            spookery_protocol::QueueArgs {
                id: None,
                round_index: None,
                actor_id: Some(actor_id.to_string()),
                verb_id: Some(verb_id.to_string()),
                target: None,
                message_to: None,
                rationale_code: String::new(),
            },
            || Ok(intent_id.to_string()),
        )
        .unwrap();
}

/// A docks copy at shop hours with the door note already left, where `edit` moves an actor.
fn copy_shop_hours_pack(label: &str, edit: impl FnOnce(&mut ecs::Writer<'_, Save>)) -> PathBuf {
    let pack = support::copy_pack("docks", label);
    let mut ecs_world = replay_world(&pack);
    ecs_world.writer().set_world_time(600);
    leave_door_note(&mut ecs_world.writer());
    edit(&mut ecs_world.writer());
    write_save(&pack, &ecs_world);
    pack
}

/// A fresh pack `pack_id` titled `title`, with the one place `place_id` named `place_name`, the
/// cast files `cast_files` holds as (actor id, file text), the docks verbs and meters, and a
/// save before round 1 that holds no actor but those the cast spawns.
fn create_bare_pack(
    (pack_id, title): (&str, &str),
    (place_id, place_name): (&str, &str),
    cast_files: &[(String, String)],
    last_round_at: &str,
) -> PathBuf {
    let pack = support::create_fresh_dir(pack_id);
    let _ = fs::remove_dir_all(&pack);
    let docks_dir = support::build_pack_dir("docks");
    write_text(
        &pack.join("pack.yaml"),
        &format!("schema: pack\nid: {pack_id}\ntitle: {title}\nsystem: {pack_id}\n"),
    );
    write_text(&pack.join("world/map.yaml"), "schema: map\npaths: []\n");
    write_text(
        &pack.join(format!("world/places/{place_id}.yaml")),
        &format!("schema: place\nid: {place_id}\nname: {place_name}\nscene: placeholder.glb\ndescription: A {place_id}.\n"),
    );
    for file in [
        "rules/verbs.yaml",
        "rules/meters.yaml",
        "world/places/placeholder.glb",
        "assets/actors/placeholder.png",
    ] {
        let dest_path = pack.join(file);
        fs::create_dir_all(dest_path.parent().unwrap()).unwrap();
        fs::copy(docks_dir.join(file), &dest_path)
            .unwrap_or_else(|err| panic!("copy {file}: {err}"));
    }
    write_text(
        &pack.join("assets/manifest.yaml"),
        "schema: assets\nactors:\n",
    );
    fs::create_dir_all(pack.join("cast")).unwrap();
    for (actor_id, text) in cast_files {
        add_actor(&pack, actor_id, text);
    }
    let pack_rev = loader::hash(&pack).unwrap();
    let rules_rev = spookery_engine::testing::RULES_REV;
    let save = format!(
        "\
schema: save
world: {pack_id}
pack_rev: \"{pack_rev}\"
rules_rev: {rules_rev}
state_rev: 0
round_index: 0
world_time: 0
last_round_at: \"{last_round_at}\"
"
    );
    let save = spookery_engine::parse_save(&save).unwrap_or_else(|err| panic!("save: {err:?}"));
    let mut ecs_world = ecs::World::new(save);
    support::spawn_and_migrate_before_round_1(&pack, &mut ecs_world.writer());
    write_text(
        &pack.join("state/save.yaml"),
        &emit_save(&ecs_world).unwrap(),
    );
    pack
}

#[when(expr = "the evening round runs with Rowan away")]
fn the_evening_round_runs(world: &mut World) {
    let pack = support::copy_pack("docks", "evening");
    commit_empty_round(&pack);
    world.pack = Some(pack);
}

#[given(expr = "the shop opens in the morning with the note already left")]
fn the_shop_opens_in_the_morning(world: &mut World) {
    let pack = copy_shop_hours_pack("morning", |writer| {
        support::set_position(writer, "rowan", "docks_street");
    });
    world.pack = Some(pack);
}

#[when(expr = "an empty round plays")]
fn an_empty_round_plays(world: &mut World) {
    commit_empty_round(world.pack());
}

#[when(expr = "the morning round runs and the shelf already holds 6 lamp oil")]
fn the_morning_round_caps_the_shelf(world: &mut World) {
    let pack = copy_shop_hours_pack("capped", |writer| {
        support::set_position(writer, "rowan", "docks_street");
        let shop = entity::Id::Place("docks_shop".into());
        let stock = writer.reader().get::<component::Item>(&shop);
        let count = i64::from(stock.get("lamp_oil").copied().unwrap_or(0));
        (writer.get_mut::<component::Item>(&shop))
            .shift("lamp_oil", 6 - count, None)
            .unwrap();
    });
    commit_empty_round(&pack);
    world.pack = Some(pack);
}

#[when(expr = "an off-hours round runs with the note already left")]
fn an_off_hours_round_runs(world: &mut World) {
    let pack = support::copy_pack("docks", "off-hours");
    {
        let mut ecs_world = replay_world(&pack);
        leave_door_note(&mut ecs_world.writer());
        write_save(&pack, &ecs_world);
    }
    commit_empty_round(&pack);
    world.pack = Some(pack);
}

#[when(expr = "Rowan stands with Mira during shop hours")]
fn rowan_stands_with_mira(world: &mut World) {
    let pack = copy_shop_hours_pack("present", |writer| {
        support::set_position(writer, "mira", "docks_shop");
    });
    let mut session = resume(&pack);
    session
        .commit_round(&build_rowan_presence())
        .unwrap_or_else(|err| panic!("round: {err}"));
    drop(session);
    world.pack = Some(pack);
}

#[when(expr = "the GM queues Mira's restock in front of Rowan")]
fn the_gm_queues_miras_restock(world: &mut World) {
    let pack = copy_shop_hours_pack("gm-restock", |writer| {
        support::set_position(writer, "mira", "docks_shop");
    });
    let mut session = resume(&pack);
    queue_gm_intent(&mut session, "gm-1", "mira", "restock_lamp_oil");
    session.commit_round(&build_rowan_presence()).unwrap();
    drop(session);
    world.pack = Some(pack);
}

/// A docks copy at shop hours with the door note left and Rowan on the street, so Mira's
/// restock is the habit she runs in the next round, held open by a writer.
#[given(expr = "Mira's restock habit runs in the next round")]
fn miras_restock_runs_in_the_next_round(world: &mut World) {
    let pack = copy_shop_hours_pack("habit-id", |writer| {
        support::set_position(writer, "rowan", "docks_street");
    });
    world.writer = Some(Writer {
        session: resume(&pack),
    });
    world.pack = Some(pack);
}

#[given(expr = "Rowan has queued a verb")]
fn rowan_has_queued_a_verb(world: &mut World) {
    let session = &mut world.writer.as_mut().expect("a writer").session;
    session
        .queue_player_verb(&build_rowan_presence(), &"rowan".into(), "wait", None)
        .unwrap_or_else(|refusal| panic!("wait: {refusal:?}"));
}

#[when(expr = "the GM queues an intent whose id is that habit's id for the next round")]
fn the_gm_queues_the_habits_id(world: &mut World) {
    let session = &mut world.writer.as_mut().expect("a writer").session;
    let ecs_world = session.world();
    let next_round_index = ecs_world.round_index + 1;
    let habit_id = support::build_habit_id(
        &ecs_world.world_id,
        next_round_index,
        "mira",
        "restock_lamp_oil",
    );
    let spec = build_intent(&habit_id, "bram", "wait", None);
    world.gm_queue_refusal = session
        .queue_gm_intent(&build_rowan_presence(), spec, || {
            panic!("the GM chose the id")
        })
        .err();
}

#[then(expr = "the GM's queue is refused {word}")]
fn the_gms_queue_is_refused(world: &mut World, code: String) {
    let refused_code = world
        .gm_queue_refusal
        .as_ref()
        .map(|reason| reason.as_str());
    assert_eq!(refused_code, Some(code.as_str()));
}

#[then(expr = "the GM intent is not queued")]
fn the_gm_intent_is_not_queued(world: &mut World) {
    let session = &world.writer.as_ref().expect("a writer").session;
    let sources = session.queued_intents().iter().map(|intent| intent.source);
    assert_eq!(sources.collect::<Vec<_>>(), [Source::Player]);
}

#[when(expr = "the round plays")]
fn the_round_plays(world: &mut World) {
    let mut session = world.writer.take().expect("a writer").session;
    let output = session
        .commit_round(&build_rowan_presence())
        .unwrap_or_else(|err| panic!("round: {err}"));
    world.refusals = support::list_refusals(&output.reports);
}

#[then(expr = "Rowan's verb lands")]
fn rowans_verb_lands(world: &mut World) {
    assert_eq!(world.refusals, "");
    let ecs_world = replay_world(world.pack());
    assert_eq!(read_act(&ecs_world, "rowan").last_act_round, 1);
}

#[then(expr = "Mira's restock runs")]
fn miras_restock_runs(world: &mut World) {
    assert_eq!(count_lamp_oil(&replay_world(world.pack())), 8);
}

/// The GM queues 12 waits for Aldric and then Mira's door note, one more than the round has
/// room for.
#[when(expr = "the GM queues the door note after 12 waits")]
fn the_gm_queues_the_door_note(world: &mut World) {
    let pack = support::copy_pack("docks", "claimed");
    {
        let mut ecs_world = replay_world(&pack);
        support::set_position(&mut ecs_world.writer(), "mira", "docks_shop");
        write_save(&pack, &ecs_world);
    }
    let mut session = resume(&pack);
    for index in 1..=12 {
        queue_gm_intent(&mut session, &format!("gm-{index}"), "aldric", "wait");
    }
    queue_gm_intent(&mut session, "gm-13", "mira", "leave_door_note");
    session.commit_round(&build_rowan_presence()).unwrap();
    drop(session);
    world.pack = Some(pack);
}

#[when(expr = "Mira is busy and a round runs")]
fn mira_is_busy(world: &mut World) {
    let pack = copy_shop_hours_pack("busy", |writer| {
        (writer.get_mut::<component::Act>(&entity::Id::Actor("mira".into())))
            .set_busy(u64::MAX, None)
            .unwrap();
        support::set_position(writer, "rowan", "docks_street");
    });
    commit_empty_round(&pack);
    world.pack = Some(pack);
}

#[when(expr = "fifty NPCs share one round")]
fn fifty_npcs_share_one_round(world: &mut World) {
    let cast_files: Vec<(String, String)> = (1..=50)
        .map(|index| {
            let actor_id = format!("n{index}");
            let text = format!(
                "\
schema: cast
id: {actor_id}
control_type: npc
place: yard
idle:
  eligible: true
rules:
  - id: hold
    when: habit
    do: []
examine_text: {actor_id}
"
            );
            (actor_id, text)
        })
        .collect();
    let pack = create_bare_pack(
        ("crowd", "Crowd"),
        ("yard", "Yard"),
        &cast_files,
        "2026-01-01T00:00:00Z",
    );
    commit_empty_round(&pack);
    world.pack = Some(pack);
}

#[then(expr = "the shop holds {int} lamp oil")]
fn the_shop_holds_lamp_oil(world: &mut World, oil: u32) {
    assert_eq!(count_lamp_oil(&replay_world(world.pack())), oil);
}

#[then(expr = "the notes left are {string}")]
fn the_notes_left_are(world: &mut World, note_ids: String) {
    let ecs_world = replay_world(world.pack());
    assert_eq!(list_note_ids(&ecs_world).join(" "), note_ids);
}

#[then(expr = "the door note is left in {word}")]
fn the_door_note_is_left_in(world: &mut World, place_id: String) {
    assert_eq!(
        read_door_note(world).place_id,
        Some(place_id.as_str().into())
    );
}

#[then(expr = "the door note is addressed to {word}")]
fn the_door_note_is_addressed_to(world: &mut World, actor_id: String) {
    let to_ids = read_door_note(world).to_ids;
    assert_eq!(to_ids, BTreeSet::from([actor_id.as_str().into()]));
}

#[then(expr = "{word} has not acted")]
fn has_not_acted(world: &mut World, actor_id: String) {
    let ecs_world = replay_world(world.pack());
    assert_eq!(
        read_act(&ecs_world, &actor_id).last_act_round,
        0,
        "{actor_id} acted"
    );
}

#[then(expr = "round {int} is committed and {int} of the {int} NPCs acted in it")]
fn npcs_acted_in_the_round(
    world: &mut World,
    round_index: u64,
    acted_count: usize,
    expected_npc_count: usize,
) {
    let ecs_world = replay_world(world.pack());
    assert_eq!(ecs_world.round_index, round_index);
    let control_types = ecs_world.reader().query::<&component::ControlType>();
    let npc_count = (control_types.iter())
        .filter(|(_, control_type)| !control_type.is_pc())
        .count();
    assert_eq!(npc_count, expected_npc_count);
    let acts = ecs_world.reader().query::<&component::Act>();
    let acted = (acts.iter())
        .filter(|(_, act)| act.get().last_act_round == round_index)
        .count();
    assert_eq!(acted, acted_count);
}

#[given(expr = "the docks pack, where Mira's door-note habit is due")]
fn the_docks_pack_where_miras_door_note_is_due(world: &mut World) {
    let pack = support::copy_pack("docks", "habit-ineligible");
    let session = spookery_engine::peek(&pack).unwrap_or_else(|err| panic!("open: {err}"));
    let view = session
        .perceive(&spookery_engine::Presence::default(), "mira")
        .unwrap_or_else(|err| panic!("perceive: {err}"));
    assert!(view
        .habit_ids
        .iter()
        .any(|habit_id| habit_id == "leave_door_note"));
    world.pack = Some(pack);
}

#[when(expr = "the GM queues mira wait and an empty round plays")]
fn the_gm_queues_mira_wait(world: &mut World) {
    let wait = build_intent("gm-wait", "mira", "wait", None);
    run_queued(world.pack(), &[], vec![wait]);
}

#[then(expr = "the wait lands, and Mira's habit does not run because she already acted this round")]
fn the_wait_lands_and_mira_leaves_no_note(world: &mut World) {
    let ecs_world = replay_world(world.pack());
    assert_eq!(read_act(&ecs_world, "mira").last_act_round, 1);
    let notes = ecs_world.reader().get::<Note>(&entity::Id::World);
    assert!(
        !notes.contains("note_mira_door"),
        "the door note was stored"
    );
}

#[given(expr = "a bare pack whose last round was at {string}")]
fn a_bare_pack_whose_last_round_was_at(world: &mut World, last_round_at: String) {
    let rowan = "schema: cast
id: rowan
control_type: pc
place: gate
name: Rowan
examine_text: Rowan.
";
    let cast_files = [("rowan".to_string(), rowan.to_string())];
    let pack = create_bare_pack(("ex", "Ex"), ("gate", "Gate"), &cast_files, &last_round_at);
    world.pack_files_before = support::read_files(&pack);
    world.pack = Some(pack);
}

#[when(expr = "a player verb commits at {string}")]
fn a_player_verb_commits_at(world: &mut World, timestamp_utc: String) {
    let presence = build_rowan_presence();
    let mut session = resume(world.pack());
    session
        .queue_player_verb(&presence, &"rowan".into(), "wait", None)
        .unwrap_or_else(|err| panic!("wait: {}", err.code.as_str()));
    session
        .commit_then_fast_forward(&presence, parse_utc(&timestamp_utc))
        .unwrap_or_else(|err| panic!("commit: {err}"));
}

#[when(expr = "the session wakes at {string}")]
fn the_session_wakes_at(world: &mut World, timestamp_utc: String) {
    resume(world.pack())
        .commit_due_idle_rounds(parse_utc(&timestamp_utc))
        .unwrap_or_else(|err| panic!("catch-up: {err}"));
}

#[then(expr = "a wake at {string} is refused {word}")]
fn a_wake_is_refused(world: &mut World, timestamp_utc: String, code: String) {
    let refusal = resume(world.pack()).commit_due_idle_rounds(parse_utc(&timestamp_utc));
    assert_eq!(
        refusal.err().map(|reason| reason.as_str()),
        Some(code.as_str())
    );
}

/// `timestamp_utc`, an RFC 3339 time at or after the epoch, as Unix seconds.
fn parse_utc(timestamp_utc: &str) -> u64 {
    let date_time = chrono::DateTime::parse_from_rfc3339(timestamp_utc)
        .unwrap_or_else(|err| panic!("{timestamp_utc}: {err}"));
    u64::try_from(date_time.timestamp()).unwrap()
}

#[then(expr = "the save is at round {int} and state_rev {int}, with world_time {int}")]
fn the_save_is_at_round(world: &mut World, round_index: u64, state_rev: u64, world_time: u64) {
    let session = spookery_engine::peek(world.pack()).unwrap_or_else(|err| panic!("peek: {err}"));
    let ecs_world = session.world();
    assert_eq!(ecs_world.round_index, round_index);
    assert_eq!(ecs_world.state_rev, state_rev);
    assert_eq!(ecs_world.world_time, world_time);
}

#[then(expr = "last_round_at is {string}")]
fn last_round_at_is(world: &mut World, last_round_at: String) {
    let session = spookery_engine::peek(world.pack()).unwrap_or_else(|err| panic!("peek: {err}"));
    assert_eq!(session.world().last_round_at, last_round_at);
}

fn read_rowan_debt(pack: &Path) -> i64 {
    let rowan = entity::Id::Actor("rowan".into());
    let (defs, ecs_world) = (support::load_defs(pack), replay_world(pack));
    support::read_meter_value(&defs, &ecs_world, &rowan, "assassination_debt")
        .unwrap_or_else(|err| panic!("assassination_debt: {err}"))
}

#[given(expr = "rowan's {string} meter is {int}")]
fn rowans_meter_is(world: &mut World, meter_id: String, base: i64) {
    assert_eq!(meter_id, "assassination_debt");
    let pack = support::copy_pack("docks", "debt");
    assert_eq!(read_rowan_debt(&pack), base);
    support::edit_save(&pack, |writer| {
        (writer.get_mut::<component::Meter>(&entity::Id::Actor("rowan".into())))
            .set(&meter_id, Some(component::Meter { base, offset: 0 }))
            .unwrap();
    });
    world.pack = Some(pack);
}

#[given(expr = "Mira's first habit advances it, with \"if: players >= 1\"")]
fn mira_advances_the_debt_first(world: &mut World) {
    let pack = world.pack();
    let rule = "\
rules:
  - id: debt_grows
    when: habit
    if:
      - players:
          op: \">=\"
          value: 1
    do:
      - meter:
          of: rowan
          id: assassination_debt
          add: 1
";
    let cast_path = pack.join("cast/mira.yaml");
    let text = fs::read_to_string(&cast_path).unwrap();
    write_text(&cast_path, &text.replacen("rules:\n", rule, 1));
    match_save_to_pack(pack);
    let defs = loader::run(pack).unwrap_or_else(|err| panic!("load: {err:?}"));
    let rule_ids = defs.rules.list_ids_in_order();
    let mira_rule_ids = rule_ids.iter().filter(|id| id.starts_with("cast:mira/"));
    assert_eq!(
        mira_rule_ids.into_iter().next(),
        Some(&"cast:mira/debt_grows")
    );
}

#[when(expr = "twelve empty rounds pass")]
fn twelve_empty_rounds_pass(world: &mut World) {
    for _ in 1..=12 {
        commit_empty_round(world.pack());
    }
}

#[then(expr = "round {int} is committed")]
fn round_is_committed(world: &mut World, round_index: u64) {
    assert_eq!(replay_world(world.pack()).round_index, round_index);
}

#[then(expr = "assassination_debt is still {int}")]
fn the_debt_is_still(world: &mut World, value: i64) {
    assert_eq!(read_rowan_debt(world.pack()), value);
}
