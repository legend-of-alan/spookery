//! Habits that the clock and the room run, catch-up rounds that run them while nobody plays, and
//! the debt rule that waits for a seated player.

use cucumber::{given, then, when};

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use spookery_engine::testing::{
    self as support, match_save_to_pack, play_empty_round, read_act, read_position_text,
    replay_world, resume, write_save,
};
use spookery_engine::{component, ecs, emit_save, entity, loader, Note, Save};

use super::pack_copy::{build_empty_world, write_text};
use crate::{build_rowan_presence, World};

/// The lamp oil on the Docks Shop's shelf.
pub(crate) fn count_lamp_oil(world: &ecs::World<Save>) -> u32 {
    let shop = entity::Id::Place("docks_shop".into());
    let items = world.reader().get::<component::Item>(&shop);
    *items.get("lamp_oil").expect("lamp_oil missing")
}

fn build_door_note() -> Note {
    Note {
        to_ids: BTreeSet::from(["rowan".into()]),
        place_id: Some("docks_shop".into()),
        text: "Back at dusk. Oil on the shelf.".to_string(),
    }
}

/// Leave Mira's door note, as her habit would.
fn leave_door_note(world: &mut ecs::Writer<'_, Save>) {
    let left = world
        .get_mut::<Note>(&entity::Id::World)
        .leave("note_mira_door", build_door_note());
    left.unwrap();
}

/// The ids of the notes left in the world, in order.
fn list_note_ids(world: &ecs::World<Save>) -> Vec<&str> {
    let notes = world.reader().get::<Note>(&entity::Id::World);
    notes.iter().map(|(id, _)| id).collect()
}

/// The door note left in the scenario's pack.
fn read_door_note(world: &World) -> Note {
    let now = replay_world(world.pack());
    let notes = now.reader().get::<Note>(&entity::Id::World);
    notes.get("note_mira_door").expect("the door note").clone()
}

fn queue_gm_intent(opened: &mut spookery_engine::Session, id: &str, actor: &str, verb_id: &str) {
    opened
        .queue_gm_intent(
            &spookery_engine::Presence::default(),
            spookery_protocol::QueueArgs {
                id: None,
                round_index: None,
                actor_id: Some(actor.to_string()),
                verb_id: Some(verb_id.to_string()),
                target: None,
                message_to: None,
                rationale_code: String::new(),
            },
            || Ok(id.to_string()),
        )
        .unwrap();
}

/// A docks copy at shop hours with the door note already left, where `edit` moves an actor.
fn copy_shop_hours_pack(label: &str, edit: impl FnOnce(&mut ecs::Writer<'_, Save>)) -> PathBuf {
    let pack = support::copy_pack("docks", label);
    let mut world = replay_world(&pack);
    world.writer().set_world_time(600);
    leave_door_note(&mut world.writer());
    edit(&mut world.writer());
    write_save(&pack, &world);
    pack
}

/// Put `actor_id` in `place_id`.
fn set_position(world: &mut ecs::Writer<'_, Save>, actor_id: &str, place_id: &str) {
    world
        .get_mut::<component::Position>(&entity::Id::Actor(actor_id.into()))
        .set(place_id)
        .unwrap();
}

#[when(expr = "the evening round runs with Rowan away")]
fn the_evening_round_runs(world: &mut World) {
    let pack = support::copy_pack("docks", "evening");
    play_empty_round(&pack);
    world.pack = Some(pack);
}

#[when(expr = "the morning round runs with the note already left")]
fn the_morning_round_runs(world: &mut World) {
    let pack = copy_shop_hours_pack("morning", |now| {
        set_position(now, "rowan", "docks_street");
    });
    assert_eq!(
        read_position_text(&replay_world(&pack), "mira"),
        "mira_rooms"
    );
    play_empty_round(&pack);
    world.pack = Some(pack);
}

#[when(expr = "the morning round runs and the shelf already holds 6 lamp oil")]
fn the_morning_round_caps_the_shelf(world: &mut World) {
    let pack = copy_shop_hours_pack("capped", |now| {
        set_position(now, "rowan", "docks_street");
        let shop = entity::Id::Place("docks_shop".into());
        let stock = now.reader().get::<component::Item>(&shop);
        let count = i64::from(stock.get("lamp_oil").copied().unwrap_or(0));
        (now.get_mut::<component::Item>(&shop))
            .shift("lamp_oil", 6 - count, None)
            .unwrap();
    });
    play_empty_round(&pack);
    world.pack = Some(pack);
}

#[when(expr = "an off-hours round runs with the note already left")]
fn an_off_hours_round_runs(world: &mut World) {
    let pack = support::copy_pack("docks", "off-hours");
    {
        let mut world = replay_world(&pack);
        leave_door_note(&mut world.writer());
        write_save(&pack, &world);
    }
    play_empty_round(&pack);
    world.pack = Some(pack);
}

#[when(expr = "Rowan stands with Mira during shop hours")]
fn rowan_stands_with_mira(world: &mut World) {
    let pack = copy_shop_hours_pack("present", |now| set_position(now, "mira", "docks_shop"));
    let mut opened = resume(&pack);
    let wall = opened.world().last_round_at.clone();
    opened
        .play(&build_rowan_presence(), &wall)
        .unwrap_or_else(|err| panic!("round: {err}"));
    drop(opened);
    world.pack = Some(pack);
}

#[when(expr = "the GM queues Mira's restock in front of Rowan")]
fn the_gm_queues_miras_restock(world: &mut World) {
    let pack = copy_shop_hours_pack("gm-restock", |now| set_position(now, "mira", "docks_shop"));
    let mut opened = resume(&pack);
    let wall = opened.world().last_round_at.clone();
    queue_gm_intent(&mut opened, "gm-1", "mira", "restock_lamp_oil");
    opened.play(&build_rowan_presence(), &wall).unwrap();
    drop(opened);
    world.pack = Some(pack);
}

/// With room for one intent, the GM queues Bram's wait and then Mira's door note.
#[when(expr = "the GM queues the door note ahead of a wait")]
fn the_gm_queues_the_door_note(world: &mut World) {
    let pack = support::copy_pack("docks", "claimed");
    let budget = pack.join("rules/budget.yaml");
    let text = fs::read_to_string(&budget).unwrap();
    fs::write(
        &budget,
        text.replace("max_intents_applied: 12", "max_intents_applied: 1"),
    )
    .unwrap();
    match_save_to_pack(&pack);
    {
        let mut world = replay_world(&pack);
        set_position(&mut world.writer(), "mira", "docks_shop");
        write_save(&pack, &world);
    }
    let mut opened = resume(&pack);
    let wall = opened.world().last_round_at.clone();
    for (id, actor, verb_id) in [
        ("gm-1", "bram", "wait"),
        ("gm-2", "mira", "leave_door_note"),
    ] {
        queue_gm_intent(&mut opened, id, actor, verb_id);
    }
    opened.play(&build_rowan_presence(), &wall).unwrap();
    drop(opened);
    world.pack = Some(pack);
}

#[when(expr = "Mira is busy and a round runs")]
fn mira_is_busy(world: &mut World) {
    let pack = copy_shop_hours_pack("busy", |now| {
        (now.get_mut::<component::Act>(&entity::Id::Actor("mira".into())))
            .set_busy(u64::MAX, None)
            .unwrap();
        set_position(now, "rowan", "docks_street");
    });
    play_empty_round(&pack);
    world.pack = Some(pack);
}

#[when(expr = "fifty NPCs share one round")]
fn fifty_npcs_share_one_round(world: &mut World) {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let pack = support::create_fresh_dir("budget");
    let _ = fs::remove_dir_all(&pack);
    let rules = manifest.join("../../tests/packs/docks/rules");
    write_text(
        &pack.join("pack.yaml"),
        "\
schema: pack
id: crowd
title: Crowd
system: crowd
",
    );
    write_text(
        &pack.join("world/map.yaml"),
        "schema: map
paths: []
",
    );
    write_text(
        &pack.join("world/places/yard.md"),
        "\
---
schema: place
id: yard
name: Yard
---
A yard.
",
    );
    for index in 1..=50 {
        let id = format!("n{index}");
        write_text(
            &pack.join(format!("cast/{id}.md")),
            &format!(
                "\
---
schema: cast
id: {id}
control_type: npc
place: yard
idle:
  eligible: true
rules:
  - id: hold
    when: habit
    do: []
---
{id}
"
            ),
        );
    }
    for file in ["verbs.yaml", "meters.yaml", "budget.yaml"] {
        let dest = pack.join("rules").join(file);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(rules.join(file), &dest).unwrap();
    }
    let rev = loader::hash(&pack).unwrap();
    let mut ecs_world = build_empty_world("crowd", &rev);
    support::spawn_and_migrate_before_round_1(&pack, &mut ecs_world.writer());
    write_text(
        &pack.join("state/save.yaml"),
        &emit_save(&ecs_world).unwrap(),
    );
    play_empty_round(&pack);
    world.pack = Some(pack);
}

#[then(expr = "the shop holds {int} lamp oil")]
fn the_shop_holds_lamp_oil(world: &mut World, oil: u32) {
    assert_eq!(count_lamp_oil(&replay_world(world.pack())), oil);
}

#[then(expr = "the notes left are {string}")]
fn the_notes_left_are(world: &mut World, note_ids: String) {
    let now = replay_world(world.pack());
    assert_eq!(list_note_ids(&now).join(" "), note_ids);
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
    let now = replay_world(world.pack());
    assert_eq!(
        read_act(&now, &actor_id).last_act_round,
        0,
        "{actor_id} acted"
    );
}

#[then(expr = "round {int} is committed and between {int} and {int} of the {int} NPCs acted in it")]
fn some_npcs_acted_in_the_round(
    world: &mut World,
    round_index: u64,
    fewest: usize,
    most: usize,
    npcs: usize,
) {
    let now = replay_world(world.pack());
    assert_eq!(now.round_index, round_index);
    let control_types = now.reader().query::<&component::ControlType>();
    let npc_count = (control_types.iter())
        .filter(|(_, control_type)| !control_type.is_pc())
        .count();
    assert_eq!(npc_count, npcs);
    let acts = now.reader().query::<&component::Act>();
    let acted = (acts.iter())
        .filter(|(_, act)| act.get().last_act_round == round_index)
        .count();
    assert!((fewest..=most).contains(&acted), "acted {acted}");
}

fn play_idle_for(hours: u64, rounds: u64) {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let pack = support::create_fresh_dir("play_idle");
    let _ = fs::remove_dir_all(&pack);
    let rules = manifest.join("../../tests/packs/docks/rules");
    write_text(
        &pack.join("pack.yaml"),
        "\
schema: pack
id: ex
title: Ex
system: ex
",
    );
    write_text(
        &pack.join("world/map.yaml"),
        "schema: map
paths: []
",
    );
    write_text(
        &pack.join("world/places/gate.md"),
        "\
---
schema: place
id: gate
name: Gate
---
A gate.
",
    );
    write_text(
        &pack.join("cast/rowan.md"),
        "\
---
schema: cast
id: rowan
control_type: pc_template
place: gate
name: Rowan
---
Rowan.
",
    );
    for file in ["verbs.yaml", "meters.yaml", "budget.yaml"] {
        fs::copy(rules.join(file), {
            let dest = pack.join("rules").join(file);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            dest
        })
        .unwrap_or_else(|err| panic!("copy {file}: {err}"));
    }
    let rev = loader::hash(&pack).unwrap();
    let mut world = build_empty_world("ex", &rev);
    support::spawn_and_migrate_before_round_1(&pack, &mut world.writer());
    write_text(&pack.join("state/save.yaml"), &emit_save(&world).unwrap());
    let place_before = fs::read(pack.join("world/places/gate.md")).unwrap();
    let cast_before = fs::read(pack.join("cast/rowan.md")).unwrap();
    let mut opened = resume(&pack);
    let wall = opened.world().last_round_at.clone();
    opened
        .play_idle(&wall, hours)
        .unwrap_or_else(|err| panic!("catch-up: {err}"));
    let saved = spookery_engine::startup::peek(&pack).unwrap_or_else(|err| panic!("peek: {err}"));
    let world = saved.world();
    assert_eq!(world.state_rev, rounds, "{hours} hours");
    assert_eq!(world.round_index, rounds);
    assert_eq!(world.world_time, rounds * 60);
    assert_eq!(world.last_round_at, "2026-01-01T00:00:00Z");
    assert_eq!(
        fs::read(pack.join("world/places/gate.md")).unwrap(),
        place_before
    );
    assert_eq!(fs::read(pack.join("cast/rowan.md")).unwrap(), cast_before);
    let _ = fs::remove_dir_all(&pack);
}

#[when(expr = "seventy-two hours of catch-up run")]
fn seventy_two_hours_of_catch_up_run(_world: &mut World) {
    play_idle_for(72, 12);
}

#[when(expr = "one hour of catch-up runs")]
fn one_hour_of_catch_up(_world: &mut World) {
    play_idle_for(1, 8);
}

fn read_rowan_debt(pack: &Path) -> i64 {
    let rowan = entity::Id::Actor("rowan".into());
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    support::read_meter_value(&defs, &now, &rowan, "assassination_debt")
        .unwrap_or_else(|err| panic!("assassination_debt: {err}"))
}

#[given(expr = "rowan's {string} meter is {int}")]
fn rowans_meter_is(world: &mut World, key: String, value: i64) {
    assert_eq!(key, "assassination_debt");
    let pack = support::copy_pack("docks", "debt");
    assert_eq!(read_rowan_debt(&pack), value);
    world.pack = Some(pack);
}

#[given(expr = "the rule that advances it has {string}")]
fn the_debt_rule_has(world: &mut World, guard: String) {
    assert_eq!(guard, "if: players >= 1");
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
          of: self
          id: assassination_debt
          add: 1
---
Rowan";
    let path = pack.join("cast/pc-rowan.md");
    let text = fs::read_to_string(&path).unwrap();
    write_text(&path, &text.replacen("---\nRowan", rule, 1));
    match_save_to_pack(pack);
    let defs = loader::run(pack).unwrap_or_else(|err| panic!("load: {err:?}"));
    let rule_ids = defs.rules.list_ids_in_order();
    assert!(rule_ids.contains(&"cast:rowan/debt_grows"), "{rule_ids:?}");
}

#[when(expr = "twelve empty rounds pass")]
fn twelve_empty_rounds_pass(world: &mut World) {
    for _ in 1..=12 {
        play_empty_round(world.pack());
    }
    assert_eq!(
        replay_world(world.pack()).round_index,
        12,
        "twelve empty-table rounds commit"
    );
}

#[then(expr = "assassination_debt is still {int}")]
fn the_debt_is_still(world: &mut World, value: i64) {
    assert_eq!(read_rowan_debt(world.pack()), value);
}
