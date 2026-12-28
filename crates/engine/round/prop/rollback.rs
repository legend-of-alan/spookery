//! The scenario this property checks:
//!
//! ```gherkin
//! Feature: A rollback puts the save back exactly
//!
//!   Scenario: Random writes to every store under nested savepoints roll back to each savepoint's save
//!     Given the docks pack, with Mira holding one brass key, a flag Mira can carry, two flags and a meter the street can carry, a story with a meter and a flag, a world meter, and a fatigue on vigor
//!     When random effects on every store, the actor's area and transform, floor items, equipment, visited areas and action state included, land under savepoints opened and rolled back at random, Mira's memory of the shop's exits written over among them, and the world time moves as a round moves it
//!     Then each rollback leaves the save, its world time included, as it was when its savepoint was taken
//!     And each read of the net changes reports every meter whose value moved since the reports were last read
//!     And rolling back to the first savepoint leaves no change to report
//! ```
//!
//! Deterministic in CI: 64 cases, seed `0x0018_0018`, no failure file.

use std::collections::BTreeMap;

use crate::game::change::{self, Change};
use crate::game::ecs::{self, Component as _};
use crate::game::entity::component::{self, Meter, Transform, WindowCount};
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{self, ActorId, AreaId};
use crate::game::pack_defs::grid::Position;
use crate::game::pack_defs::item::EquipmentSlot;
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::{self, Intent, Source, Target};
use crate::loader;
use crate::round::stages::triggers;
use crate::rules::effect::{self, Effect};
use crate::rules::meter;
use crate::startup;
use crate::storage::save;
use crate::testing::copy_pack;
use spookery_protocol::{ChangeValue, Rotation};

use super::support::{build_runner_config, parse_world, TempPack};
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{TestCaseError, TestRunner};

#[derive(Clone, Debug)]
enum Step {
    Savepoint,
    Rollback,
    NetChanges,
    Item(&'static str, &'static str, i64),
    FloorItem(Position, &'static str, i64),
    Meter(entity::Id, &'static str, i64),
    Fatigue(i64),
    Expire,
    Flag(entity::Id, &'static str, bool),
    Area(&'static str),
    Transform(Transform),
    Equip(&'static str),
    Unequip(&'static str),
    Note,
    Act(u32),
    ResetIdleWindowCount,
    Busy(bool),
    WriteVisits,
    SeeExits(bool),
    Advance,
}

#[test]
fn nested_rollbacks_put_the_save_back_exactly() {
    let pack = TempPack(copy_pack("docks", "rollback"));
    let path = pack.0.join("state/save.yaml");
    let text = std::fs::read_to_string(&path).expect("the docks save");
    assert!(
        !text.contains("\n  \"area:docks_street\":"),
        "the street holds something"
    );
    let mouse_items = "\nitems:\n  harbormouse:\n    tonic: 1\n";
    let actor_items = &format!("{mouse_items}  mira:\n    brass_key: 1\n");
    let edited = text.replacen(mouse_items, actor_items, 1);
    assert!(edited.contains(actor_items), "Mira holds no key");
    let edited = save::parse(&edited).expect("the edited save reads");
    let edited = save::emit(&edited).expect("the edited save writes");
    std::fs::write(&path, edited).expect("write the save");
    let opened = startup::open(&pack.0).expect("docks pack opens");
    let mut defs = loader::run(&pack.0).expect("the docks defs");
    let key = defs.items.get_mut("brass_key").expect("the brass key");
    key.equipment_slot = Some(EquipmentSlot::Weapon);
    let tale = pack_defs::story::Def {
        flag_ids: Vec::new(),
        meter_bases: BTreeMap::new(),
        name: "tale".to_string(),
    };
    defs.stories.insert("tale".into(), tale);
    let fatigue = pack_defs::modifier::Def {
        meter_id: "vigor".to_string(),
        max_stacks: 2,
        hidden: false,
    };
    defs.modifiers.insert("fatigue".to_string(), fatigue);
    let carried = [
        (entity::Id::Area("docks_street".into()), "glow"),
        (entity::Id::Story("tale".into()), "tension"),
        (entity::Id::World, "tide"),
    ];
    for (entity_id, meter_id) in &carried {
        let def = pack_defs::meter::Def {
            name: String::new(),
            min: 0,
            base_cap: 10,
            max: 10,
            base: 5,
            hidden: false,
            entity_id: Some(entity_id.clone()),
        };
        match entity_id {
            entity::Id::World => defs.world_meters.insert(meter_id.to_string(), def),
            _ => defs.meters.insert(meter_id.to_string(), def),
        };
    }
    let opened_save = save::emit(opened.world()).expect("the docks save writes");
    let mut world = parse_world(&opened_save);
    let tale_id = entity::Id::Story("tale".into());
    world.writer().spawn_empty(&tale_id);
    for (entity_id, meter_id) in &carried {
        let def = defs.get_meter_def(entity_id, meter_id);
        let base = Some(Meter::from_def(def.expect("the meter's def")));
        let put = world
            .writer()
            .get_mut::<Meter>(entity_id)
            .set(meter_id, base);
        put.expect("the meter goes on");
    }
    world.writer().accept();
    let start_save = save::emit(&world).expect("the start save writes");
    let mut runner = TestRunner::new(build_runner_config());
    runner
        .run(&prop::collection::vec(pick_step(), 1..40), |steps| {
            run_steps(&start_save, &defs, &steps)
        })
        .unwrap_or_else(|err| panic!("rollback property failed: {err}"));
}

/// A savepoint, with the save text as it was when it was taken.
struct OpenSavepoint {
    savepoint: ecs::Savepoint<Save>,
    saved: String,
}

fn run_steps(start_save: &str, defs: &PackDefs, steps: &[Step]) -> Result<(), TestCaseError> {
    let nobody = Presence::default();
    let mut world = parse_world(start_save);
    let mut world = world.writer();
    world.open_round();
    let intent = build_mira_intent();
    let mira = entity::Id::Actor("mira".into());
    let build_open_savepoint = |world: &ecs::World<Save>| OpenSavepoint {
        savepoint: world.build_savepoint(),
        saved: save::emit(world).expect("the save writes"),
    };
    let mut open_savepoints = vec![build_open_savepoint(&world)];
    let mut last_read = parse_world(start_save);
    for (index, step) in steps.iter().enumerate() {
        match step {
            Step::Savepoint => open_savepoints.push(build_open_savepoint(&world)),
            Step::Rollback if open_savepoints.len() > 1 => {
                let open_savepoint = open_savepoints.pop().expect("an open savepoint");
                roll_back(&mut world, open_savepoint)?;
            }
            Step::Rollback => {}
            Step::NetChanges if open_savepoints.len() == 1 => {
                let (changes, _) = triggers::net_changes::run(defs, &mut world);
                check_changed_meters_reported(defs, &last_read, &world, &changes)?;
                last_read = parse_world(&save::emit(&world).expect("the save writes"));
            }
            Step::NetChanges => {}
            Step::Expire => {
                let _ = world.expire_modifiers(u64::MAX);
            }
            Step::Act(players) => {
                let _ = world.get_mut::<component::Act>(&mira).count(1, *players);
            }
            Step::ResetIdleWindowCount => {
                let _ = world.reset_window_count(WindowCount::Idle);
            }
            Step::Busy(true) => {
                let _ = world.get_mut::<component::Act>(&mira).set_busy(9, None);
            }
            Step::Busy(false) => {
                let _ = world.get_mut::<component::Act>(&mira).take_pending();
            }
            Step::WriteVisits => {
                let _ = crate::rules::travel::write_visits(defs, &mut world);
            }
            Step::Advance => {
                let last_round_at = format!("stamp {index}");
                let _ =
                    crate::round::stages::advance::run(defs, &mut world, &nobody, &last_round_at);
                let _ = world.bump_state_rev();
            }
            Step::SeeExits(both) => {
                let exits = ["docks_street", "stairs"][..if *both { 2 } else { 1 }].iter();
                let exits = exits.map(|exit| exit.to_string()).collect();
                let _ = (world.get_mut::<component::Visit>(&mira)).set("docks_shop", exits);
            }
            _ => {
                let effect = build_effect(&world, step, index);
                let _ = effect.apply(defs, &mut world, &nobody, &intent);
            }
        }
    }
    while let Some(open_savepoint) = open_savepoints.pop() {
        roll_back(&mut world, open_savepoint)?;
    }
    let (changes, spatial_changes) = triggers::net_changes::run(defs, &mut world);
    if !changes.is_empty() || !spatial_changes.is_empty() {
        return Err(TestCaseError::fail("a rolled-back write is still reported"));
    }
    Ok(())
}

fn roll_back(
    world: &mut ecs::Writer<'_, Save>,
    open_savepoint: OpenSavepoint,
) -> Result<(), TestCaseError> {
    world.rollback(open_savepoint.savepoint);
    let now = save::emit(world).expect("the save writes");
    if now != open_savepoint.saved {
        return Err(TestCaseError::fail(format!(
            "the rollback left\n{now}\ninstead of\n{}",
            open_savepoint.saved
        )));
    }
    Ok(())
}

/// Every meter whose value differs between `last_read` and `now` is in `changes`, with the
/// value it had when the reports were last read and the value it has now.
fn check_changed_meters_reported(
    defs: &PackDefs,
    last_read: &ecs::World<Save>,
    now: &ecs::World<Save>,
    changes: &[Change],
) -> Result<(), TestCaseError> {
    let read_value = |world: &ecs::World<Save>, entity_id: &entity::Id, meter_id: &str| {
        let value = meter::read_value(defs, world, entity_id, meter_id);
        value.ok().map(ChangeValue::Number)
    };
    let meters = now.reader().query::<&Meter>();
    for (entity_id, meter_id, _) in meters.iter().flat_map(|(_, meters)| meters.iter_with_id()) {
        let (before, after) = (
            read_value(last_read, entity_id, meter_id),
            read_value(now, entity_id, meter_id),
        );
        if before == after {
            continue;
        }
        let expected_change = Change {
            key: change::Key::new(Meter::ID, entity_id, Some(meter_id)),
            before,
            after,
        };
        if !changes.contains(&expected_change) {
            return Err(TestCaseError::fail(format!(
                "{expected_change:?} is missing from {changes:?}"
            )));
        }
    }
    Ok(())
}

fn build_effect(world: &ecs::World<Save>, step: &Step, index: usize) -> Effect {
    let mira = ActorId::from("mira");
    let entity_id = entity::Id::Actor(mira.clone());
    let reader = world.reader();
    let from_area_id = (reader.get::<component::Area>(&entity_id).get()).expect("Mira's area");
    let from_transform = (reader.get::<Transform>(&entity_id).get()).expect("Mira's transform");
    let build_move = |to_area_id: AreaId, to_transform: Transform| effect::Kind::Move {
        actor_id: mira.clone(),
        from_area_id: from_area_id.clone(),
        from_transform,
        to_area_id,
        to_transform,
        arrived_at: None,
    };
    let kind = match step {
        Step::Item(actor_id, id, delta) => effect::Kind::Item {
            entity_id: entity::Id::Actor((*actor_id).into()),
            position: None,
            id: id.to_string(),
            delta: *delta,
            max: None,
        },
        Step::FloorItem(position, id, delta) => effect::Kind::Item {
            entity_id: entity::Id::Area("docks_shop".into()),
            position: Some(*position),
            id: id.to_string(),
            delta: *delta,
            max: None,
        },
        Step::Meter(entity_id, meter_id, delta) => effect::Kind::Meter {
            entity_id: entity_id.clone(),
            meter_id: meter_id.to_string(),
            write: component::meter::Write::Offset(*delta),
        },
        Step::Fatigue(add) => effect::Kind::Modifier {
            actor_id: mira.clone(),
            id: "fatigue".to_string(),
            add: *add,
            ticks: 3,
        },
        Step::Flag(entity_id, flag_id, value) => effect::Kind::Flag {
            entity_id: entity_id.clone(),
            flag_id: flag_id.to_string(),
            value: *value,
        },
        Step::Area(to_area_id) => build_move((*to_area_id).into(), from_transform),
        Step::Transform(to) => build_move(from_area_id.clone(), *to),
        Step::Equip(id) => effect::Kind::Equip {
            actor_id: mira.clone(),
            id: id.to_string(),
        },
        Step::Unequip(id) => effect::Kind::Unequip {
            actor_id: mira.clone(),
            id: id.to_string(),
        },
        Step::Note => effect::Kind::Note {
            note_id: format!("note_rollback_{index}"),
            to_ids: vec!["rowan".into()],
            area_id: Some("docks_shop".into()),
            text: "A test note.".to_string(),
        },
        Step::Savepoint
        | Step::Rollback
        | Step::NetChanges
        | Step::Expire
        | Step::Act(_)
        | Step::ResetIdleWindowCount
        | Step::Busy(_)
        | Step::WriteVisits
        | Step::SeeExits(_)
        | Step::Advance => {
            unreachable!("not an effect")
        }
    };
    Effect::new(Some(&"mira".into()), "rollback", kind)
}

fn pick_position() -> impl Strategy<Value = Position> {
    (0i32..3, 0i32..2).prop_map(|(x, y)| [x, y])
}

fn build_mira_intent() -> Intent {
    Intent {
        id: "rollback".to_string(),
        round_index: 0,
        actor_id: Some("mira".into()),
        source: Source::Engine,
        verb_id: "rollback".to_string(),
        target: Target::Empty,
        args: intent::Args::default(),
        rationale_code: String::new(),
    }
}

fn pick_step() -> impl Strategy<Value = Step> {
    let meters = vec![
        (entity::Id::Actor("mira".into()), "vigor"),
        (entity::Id::Actor("bram".into()), "vigor"),
        (entity::Id::Area("docks_street".into()), "glow"),
        (entity::Id::Story("tale".into()), "tension"),
        (entity::Id::World, "tide"),
    ];
    let flags = vec![
        (entity::Id::Actor("mira".into()), "wary"),
        (entity::Id::Area("docks_street".into()), "lit"),
        (entity::Id::Area("docks_street".into()), "busy"),
        (entity::Id::Story("tale".into()), "told"),
        (entity::Id::World, "rung"),
    ];
    prop_oneof![
        3 => Just(Step::Savepoint),
        3 => Just(Step::Rollback),
        2 => Just(Step::NetChanges),
        1 => (select(vec!["mira", "bram"]), select(vec!["lamp_oil", "brass_key"]), -3i64..=3)
            .prop_map(|(actor_id, id, delta)| Step::Item(actor_id, id, delta)),
        2 => (pick_position(), select(vec!["lamp_oil", "brass_key"]), -3i64..=3)
            .prop_map(|(position, id, delta)| Step::FloorItem(position, id, delta)),
        2 => (select(meters), -2i64..=2)
            .prop_map(|((entity_id, meter_id), delta)| Step::Meter(entity_id, meter_id, delta)),
        1 => (-2i64..=2).prop_map(Step::Fatigue),
        1 => Just(Step::Expire),
        2 => (select(flags), any::<bool>())
            .prop_map(|((entity_id, flag_id), value)| Step::Flag(entity_id, flag_id, value)),
        1 => select(vec!["docks_shop", "docks_street", "mira_rooms"]).prop_map(Step::Area),
        1 => (pick_position(), select(vec![Rotation::N, Rotation::Se]))
            .prop_map(|(position, rotation)| Step::Transform(Transform { position, rotation })),
        1 => select(vec!["brass_key", "lamp_oil"]).prop_map(Step::Equip),
        1 => select(vec!["brass_key", "lamp_oil"]).prop_map(Step::Unequip),
        1 => Just(Step::Note),
        1 => (0u32..=1).prop_map(Step::Act),
        1 => Just(Step::ResetIdleWindowCount),
        1 => any::<bool>().prop_map(Step::Busy),
        1 => Just(Step::WriteVisits),
        1 => any::<bool>().prop_map(Step::SeeExits),
        1 => Just(Step::Advance),
    ]
}
