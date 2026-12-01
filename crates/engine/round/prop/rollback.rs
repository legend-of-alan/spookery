//! The scenario this property checks:
//!
//! ```gherkin
//! Feature: A rollback puts the save back exactly
//!
//!   Scenario: Random writes to every store under nested savepoints roll back to each savepoint's save
//!     Given the docks pack, with Mira holding one brass key, a flag Mira can carry, two flags and a meter the street can carry, a story with a meter and a flag, a world meter, and a fatigue on vigor
//!     When random effects on every store, the actor's place, wielded item, visited places and action state included, land under savepoints opened and rolled back at random, Mira's memory of the shop's exits written over among them, and the clock moves as a round moves it
//!     Then each rollback leaves the save, its clock included, and the counted keys as they were when its savepoint was taken
//!     And each take reports every meter whose value moved since the last take
//!     And rolling back to the first savepoint leaves no change to report
//! ```
//!
//! Deterministic in CI: 64 cases, seed `0x0018_0018`, no failure file.

use crate::ecs::{self, Component as _};
use crate::entity;
use crate::game::change::{self, Change, ChangeValue};
use crate::game::component::{self, ActorLocation, Meter, WindowCount};
use crate::game::entity::globals;
use crate::game::{Presence, Save};
use crate::intent::{self, Intent, Source, Target};
use crate::loader;
use crate::pack_defs;
use crate::pack_defs::entity::ActorId;
use crate::pack_defs::PackDefs;
use crate::rules::effect::{self, Effect};
use crate::rules::{meter, net_change};
use crate::session;
use crate::store::save;
use crate::testing::copy_pack;

use super::support::{build_runner_config, parse_world, TempPack};
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{TestCaseError, TestRunner};

#[derive(Clone, Debug)]
enum Step {
    Savepoint,
    Rollback,
    Take,
    Item(entity::Id, &'static str, i64),
    Meter(entity::Id, &'static str, i64),
    Fatigue(i64),
    Expire,
    Flag(entity::Id, &'static str, bool),
    Walk(&'static str),
    Wield(&'static str),
    Unwield,
    Note,
    Act(u32),
    ResetIdleWindowCount,
    Busy(bool),
    NoteExits,
    SeeExits(bool),
    Advance,
}

#[test]
fn nested_rollbacks_put_the_save_back_exactly() {
    let pack = TempPack(copy_pack("docks", "rollback"));
    let path = pack.0.join("state/save.yaml");
    let text = std::fs::read_to_string(&path).expect("the docks save");
    assert!(
        !text.contains("\n    docks_street:"),
        "the street holds something"
    );
    let mouse_items = "\n  items:\n    harbormouse:\n      tonic: 1\n";
    let actor_items = &format!("{mouse_items}    mira:\n      brass_key: 1\n");
    let edited = text.replacen(mouse_items, actor_items, 1);
    assert!(edited.contains(actor_items), "Mira holds no key");
    let edited = save::parse(&edited).expect("the edited save reads");
    let edited = save::emit(&edited).expect("the edited save writes");
    std::fs::write(&path, edited).expect("write the save");
    let opened = session::Session::open(&pack.0).expect("docks pack opens");
    let mut defs = loader::run(&pack.0).expect("the docks defs");
    defs.budget.max_state_keys_mutated = 1000;
    let key = defs.items.get_mut("brass_key").expect("the brass key");
    key.tags.push("weapon".to_string());
    let tale = pack_defs::story::Def {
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
        (entity::Id::Place("docks_street".into()), "glow"),
        (entity::Id::Story("tale".into()), "tension"),
        (entity::Id::Global, "tide"),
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
            entity::Id::Global => defs.world_meters.insert(meter_id.to_string(), def),
            _ => defs.meters.insert(meter_id.to_string(), def),
        };
    }
    let opened_save = save::emit(opened.world()).expect("the docks save writes");
    let mut world = parse_world(&opened_save);
    for (entity_id, meter_id) in &carried {
        let def = defs.get_meter_def(entity_id.as_ref(), meter_id);
        let base = Some(Meter::from_def(def.expect("the meter's def")));
        let put = match entity_id {
            entity::Id::Place(id) => world.places_mut().get_mut::<Meter>(id).set(meter_id, base),
            entity::Id::Story(id) => world.stories_mut().get_mut::<Meter>(id).set(meter_id, base),
            entity::Id::Global => {
                (world.globals_mut().get_mut::<Meter>(&globals::Id)).set(meter_id, base)
            }
            _ => unreachable!("no case carries a meter on {entity_id}"),
        };
        put.expect("the meter goes on");
    }
    world.accept();
    let start_save = save::emit(&world).expect("the start save writes");
    let mut runner = TestRunner::new(build_runner_config());
    runner
        .run(&prop::collection::vec(pick_step(), 1..40), |steps| {
            play_steps(&start_save, &defs, &steps)
        })
        .unwrap_or_else(|err| panic!("rollback property failed: {err}"));
}

/// A savepoint, with the save text and the counted keys as they were when it was taken.
struct OpenSavepoint {
    point: ecs::Savepoint<Save>,
    saved: String,
    key_count: usize,
}

fn play_steps(start_save: &str, defs: &PackDefs, steps: &[Step]) -> Result<(), TestCaseError> {
    let nobody = Presence::default();
    let mut world = parse_world(start_save);
    world.open_round(defs.budget.max_state_keys_mutated);
    let intent = build_mira_intent();
    let mira = ActorId::from("mira");
    let build_open_savepoint = |world: &ecs::World<Save>| OpenSavepoint {
        point: world.build_savepoint(),
        saved: save::emit(world).expect("the save writes"),
        key_count: world.read_key_count(),
    };
    let mut open_savepoints = vec![build_open_savepoint(&world)];
    let mut taken = parse_world(start_save);
    for (index, step) in steps.iter().enumerate() {
        match step {
            Step::Savepoint => open_savepoints.push(build_open_savepoint(&world)),
            Step::Rollback if open_savepoints.len() > 1 => {
                let savepoint = open_savepoints.pop().expect("an open savepoint");
                roll_back(&mut world, savepoint)?;
            }
            Step::Rollback => {}
            Step::Take if open_savepoints.len() == 1 => {
                let changes = net_change::take(defs, &mut world);
                check_changed_meters_reported(defs, &taken, &world, &changes)?;
                taken = parse_world(&save::emit(&world).expect("the save writes"));
            }
            Step::Take => {}
            Step::Expire => {
                let _ = world.actors_mut().expire_modifiers(u64::MAX);
            }
            Step::Act(players) => {
                let _ = world
                    .actors_mut()
                    .get_mut::<component::Act>(&mira)
                    .count(1, *players);
            }
            Step::ResetIdleWindowCount => {
                let _ = (world.actors_mut()).reset_window_count(WindowCount::Idle);
            }
            Step::Busy(true) => {
                let _ = world
                    .actors_mut()
                    .get_mut::<component::Act>(&mira)
                    .set_busy(9, None);
            }
            Step::Busy(false) => {
                let _ = world
                    .actors_mut()
                    .get_mut::<component::Act>(&mira)
                    .take_pending();
            }
            Step::NoteExits => {
                let _ = crate::rules::travel::note_exits(defs, &mut world);
            }
            Step::Advance => {
                let wall = format!("wall {index}");
                let _ = crate::round::stages::advance::run(defs, &mut world, &nobody, &wall);
                let _ = world.bump_state_rev();
            }
            Step::SeeExits(both) => {
                let exits = ["docks_street", "stairs"][..if *both { 2 } else { 1 }].iter();
                let exits = exits.map(|exit| exit.to_string()).collect();
                let mut actors = world.actors_mut();
                let _ = (actors.get_mut::<component::Visit>(&mira)).set("docks_shop", exits);
            }
            _ => {
                let effect = build_effect(&world, step, index);
                let _ = effect.apply(defs, &mut world, &nobody, &intent);
            }
        }
    }
    while let Some(savepoint) = open_savepoints.pop() {
        roll_back(&mut world, savepoint)?;
    }
    if !net_change::take(defs, &mut world).is_empty() {
        return Err(TestCaseError::fail("a rolled-back write is still reported"));
    }
    Ok(())
}

fn roll_back(world: &mut ecs::World<Save>, savepoint: OpenSavepoint) -> Result<(), TestCaseError> {
    world.rollback(savepoint.point);
    let now = save::emit(world).expect("the save writes");
    if now != savepoint.saved {
        return Err(TestCaseError::fail(format!(
            "the rollback left\n{now}\ninstead of\n{}",
            savepoint.saved
        )));
    }
    if world.read_key_count() != savepoint.key_count {
        return Err(TestCaseError::fail(format!(
            "the rollback left {} keys counted instead of {}",
            world.read_key_count(),
            savepoint.key_count
        )));
    }
    Ok(())
}

/// Every actor meter whose value differs between `taken` and `now` is in `changes`, with the
/// value it had at the last take and the value it has now.
fn check_changed_meters_reported(
    defs: &PackDefs,
    taken: &ecs::World<Save>,
    now: &ecs::World<Save>,
    changes: &[Change],
) -> Result<(), TestCaseError> {
    let read_value = |world: &ecs::World<Save>, actor_id: &ActorId, meter_id: &str| {
        let entity_id = entity::Id::Actor(actor_id.clone());
        let value = meter::read_value(defs, world, &entity_id, meter_id);
        value.ok().map(ChangeValue::Number)
    };
    let meters = now.actors().query::<&Meter>();
    for (actor_id, meter_id, _) in meters.iter().flat_map(|entry| entry.iter_with_id()) {
        let (before, after) = (
            read_value(taken, actor_id, meter_id),
            read_value(now, actor_id, meter_id),
        );
        if before == after {
            continue;
        }
        let expected_change = Change {
            key: change::Key::new(Meter::ID, entity::IdRef::Actor(actor_id), Some(meter_id)),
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
    let kind = match step {
        Step::Item(entity_id, id, delta) => {
            let (actor_id, place_id) = match entity_id {
                entity::Id::Actor(id) => (Some(id.clone()), None),
                _ => (None, Some("docks_shop".into())),
            };
            effect::Kind::Item {
                actor_id,
                place_id,
                id: id.to_string(),
                delta: *delta,
                max: None,
            }
        }
        Step::Meter(entity_id, meter_id, delta) => effect::Kind::Meter {
            entity_id: entity_id.clone(),
            meter_id: meter_id.to_string(),
            write: component::meter::Write::Offset(*delta),
        },
        Step::Fatigue(add) => effect::Kind::Modifier {
            actor_id: mira,
            id: "fatigue".to_string(),
            add: *add,
            ticks: 3,
        },
        Step::Flag(entity_id, flag_id, value) => effect::Kind::Flag {
            entity_id: entity_id.clone(),
            flag_id: flag_id.to_string(),
            value: *value,
        },
        Step::Walk(to) => effect::Kind::Move {
            from: (world.actors().get::<component::Place>(&mira).get())
                .cloned()
                .unwrap_or_else(|| ActorLocation::Place("".into())),
            actor_id: mira,
            to: ActorLocation::Place((*to).into()),
            arrived_at: None,
        },
        Step::Wield(id) => effect::Kind::Wield {
            actor_id: mira,
            id: id.to_string(),
        },
        Step::Unwield => effect::Kind::Unwield { actor_id: mira },
        Step::Note => effect::Kind::Note {
            note_id: format!("note_rollback_{index}"),
            to_ids: vec!["rowan".into()],
            place_id: Some("docks_shop".into()),
            text: "A test note.".to_string(),
        },
        Step::Savepoint
        | Step::Rollback
        | Step::Take
        | Step::Expire
        | Step::Act(_)
        | Step::ResetIdleWindowCount
        | Step::Busy(_)
        | Step::NoteExits
        | Step::SeeExits(_)
        | Step::Advance => {
            unreachable!("not an effect")
        }
    };
    Effect::new(Some(&"mira".into()), "rollback", kind)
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
    let entity_id = select(vec![
        entity::Id::Actor("mira".into()),
        entity::Id::Actor("bram".into()),
        entity::Id::Place("docks_shop".into()),
    ]);
    let meters = vec![
        (entity::Id::Actor("mira".into()), "vigor"),
        (entity::Id::Actor("bram".into()), "vigor"),
        (entity::Id::Place("docks_street".into()), "glow"),
        (entity::Id::Story("tale".into()), "tension"),
        (entity::Id::Global, "tide"),
    ];
    let flags = vec![
        (entity::Id::Actor("mira".into()), "wary"),
        (entity::Id::Place("docks_street".into()), "lit"),
        (entity::Id::Place("docks_street".into()), "busy"),
        (entity::Id::Story("tale".into()), "told"),
        (entity::Id::Global, "rung"),
        (entity::Id::Path("docks_shop.stairs".into()), "open"),
    ];
    prop_oneof![
        3 => Just(Step::Savepoint),
        3 => Just(Step::Rollback),
        2 => Just(Step::Take),
        1 => (entity_id, select(vec!["lamp_oil", "brass_key"]), -3i64..=3)
            .prop_map(|(entity_id, id, delta)| Step::Item(entity_id, id, delta)),
        2 => (select(meters), -2i64..=2)
            .prop_map(|((entity_id, meter_id), delta)| Step::Meter(entity_id, meter_id, delta)),
        1 => (-2i64..=2).prop_map(Step::Fatigue),
        1 => Just(Step::Expire),
        2 => (select(flags), any::<bool>())
            .prop_map(|((entity_id, flag_id), value)| Step::Flag(entity_id, flag_id, value)),
        1 => select(vec!["docks_shop", "docks_street", "mira_rooms"]).prop_map(Step::Walk),
        1 => select(vec!["brass_key", "lamp_oil"]).prop_map(Step::Wield),
        1 => Just(Step::Unwield),
        1 => Just(Step::Note),
        1 => (0u32..=1).prop_map(Step::Act),
        1 => Just(Step::ResetIdleWindowCount),
        1 => any::<bool>().prop_map(Step::Busy),
        1 => Just(Step::NoteExits),
        1 => any::<bool>().prop_map(Step::SeeExits),
        1 => Just(Step::Advance),
    ]
}
