//! The scenario this property checks:
//!
//! ```gherkin
//! Feature: Inventory never goes negative
//!
//!   Scenario: Random item changes never leave a negative count
//!     Given the docks pack
//!     When random item effects are applied to an actor or an area
//!     Then no count is negative
//!     And a refused effect leaves the save unchanged
//!     And a positive add never leaves a count above that effect's max
//!     And taking away more than the count is refused
//! ```
//!
//! Deterministic in CI: 64 cases, seed `0x0018_0018`, no failure file.

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity;
use crate::game::{Presence, Save};
use crate::intent::{self, Intent, Source, Target};
use crate::rules::effect::{self, Effect};
use crate::session;
use crate::startup;
use crate::storage::save;
use crate::testing::copy_pack;

use super::support::{build_runner_config, parse_world, TempPack};
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{TestCaseError, TestRunner};

#[derive(Clone, Debug)]
struct ItemChange {
    entity_id: entity::Id,
    id: String,
    delta: i64,
    max: Option<i64>,
}

#[test]
fn random_item_changes_never_leave_a_negative_count() {
    let pack = TempPack(copy_pack("docks", "inventory"));
    let session = startup::open(&pack.0).expect("docks pack opens");
    let actors = session.world().reader().query::<&component::ControlType>();
    let actor_ids: Vec<entity::Id> = actors.iter().map(|(id, _)| id.clone()).collect();
    let area_ids = session.defs().areas.keys().cloned();
    let area_ids: Vec<entity::Id> = area_ids.map(entity::Id::Area).collect();
    assert!(
        actor_ids.len() >= 2 && !area_ids.is_empty(),
        "the pack needs actors and areas to shift"
    );
    let mut runner = TestRunner::new(build_runner_config());
    let strategy = pick_changes(&actor_ids, &area_ids);
    let start_save = save::emit(session.world()).expect("the docks save writes");
    runner
        .run(&strategy, |steps| {
            apply_changes(&session, &start_save, &steps)
        })
        .unwrap_or_else(|err| panic!("inventory property failed: {err}"));
}

fn apply_changes(
    session: &session::Session<()>,
    start_save: &str,
    steps: &[ItemChange],
) -> Result<(), TestCaseError> {
    let nobody = Presence::default();
    let defs = session.defs();
    let mut world = parse_world(start_save);
    let mut world = world.writer();
    world.open_round();
    let intent = build_npc_intent();
    for step in steps {
        let before = save::emit(&world).expect("the save writes");
        let exists = world.reader().contains(&step.entity_id);
        let count = count_item(&world, &step.entity_id, &step.id);
        let outcome = build_item_effect(step).apply(defs, &mut world, &nobody, &intent);
        assert_no_stored_zero(&world)?;
        if !exists {
            if outcome.is_ok() {
                return fail("an entity that does not exist accepted an item effect");
            }
            assert_same_save(&world, &before)?;
            continue;
        }
        if outcome.is_err() {
            assert_same_save(&world, &before)?;
            continue;
        }
        let got = count_item(&world, &step.entity_id, &step.id);
        if takes_more_than_count(count, step.delta) {
            return fail(format!(
                "taking {} from {count} of {} was accepted and the count is {got}",
                step.delta, step.id
            ));
        }
        if step.delta > 0 {
            if let Some(cap) = step.max.filter(|cap| *cap >= 0) {
                if i64::from(got) > cap {
                    return fail(format!("count {got} is above max {cap}"));
                }
            }
        }
    }
    Ok(())
}

fn fail(message: impl Into<String>) -> Result<(), TestCaseError> {
    Err(TestCaseError::fail(message.into()))
}

fn assert_same_save(world: &ecs::World<Save>, before: &str) -> Result<(), TestCaseError> {
    if save::emit(world).as_deref() == Ok(before) {
        Ok(())
    } else {
        fail("a refused item effect changed the save")
    }
}

/// A stored count is a `u32`, so it cannot be negative. A count of 0 is omitted.
fn assert_no_stored_zero(world: &ecs::World<Save>) -> Result<(), TestCaseError> {
    let items = world.reader().query::<&component::Item>();
    for (entity_id, item_id, count) in items.iter().flat_map(|(_, items)| items.iter_with_id()) {
        if *count == 0 {
            return fail(format!("{entity_id} stores a zero count of {item_id}"));
        }
    }
    let floor_items = world.reader().query::<&component::FloorItem>();
    for (entity_id, counts) in floor_items.iter() {
        if counts.iter().any(|(.., count)| count == 0) {
            return fail(format!("{entity_id} stores a floor item with a zero count"));
        }
    }
    Ok(())
}

fn count_item(world: &ecs::World<Save>, entity_id: &entity::Id, id: &str) -> u32 {
    let reader = world.reader();
    let floor_items = reader.get::<component::FloorItem>(entity_id);
    let on_floor = floor_items.iter().find(|(_, item_id, _)| *item_id == id);
    let items = reader.get::<component::Item>(entity_id);
    on_floor.map_or(items.get(id).copied().unwrap_or(0), |(.., count)| count)
}

fn takes_more_than_count(count: u32, delta: i64) -> bool {
    delta < 0
        && i64::from(count)
            .checked_add(delta)
            .is_some_and(|next| next < 0)
}

fn build_npc_intent() -> Intent {
    Intent {
        id: "shift-item".to_string(),
        round_index: 0,
        actor_id: Some("mira".into()),
        source: Source::Engine,
        verb_id: "shift_item".to_string(),
        target: Target::Empty,
        args: intent::Args::default(),
        rationale_code: String::new(),
    }
}

fn build_item_effect(step: &ItemChange) -> Effect {
    Effect {
        kind: effect::Kind::Item {
            entity_id: step.entity_id.clone(),
            position: matches!(step.entity_id, entity::Id::Area(_)).then_some([2, 0]),
            id: step.id.clone(),
            delta: step.delta,
            max: step.max,
        },
        actor_id: Some("mira".into()),
        intent_id: "shift-item".to_string(),
        rule_id: None,
    }
}

/// Item changes on two actors and every area, over three item ids.
fn pick_changes(
    actor_ids: &[entity::Id],
    area_ids: &[entity::Id],
) -> impl Strategy<Value = Vec<ItemChange>> {
    prop::collection::vec(
        (
            pick_entity(actor_ids, area_ids),
            pick_item_id(),
            pick_delta(),
            pick_max(),
        )
            .prop_map(|(entity_id, id, delta, max)| ItemChange {
                entity_id,
                id,
                delta,
                max,
            }),
        1..=12,
    )
}

fn pick_entity(
    actor_ids: &[entity::Id],
    area_ids: &[entity::Id],
) -> impl Strategy<Value = entity::Id> {
    let known: Vec<_> = actor_ids.iter().take(2).chain(area_ids).cloned().collect();
    prop_oneof![
        8 => select(known),
        1 => Just(entity::Id::Actor("nobody".into())),
        1 => Just(entity::Id::Area("nowhere".into())),
    ]
}

fn pick_item_id() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("lamp_oil".to_string()),
        Just("coin".to_string()),
        Just("rope".to_string()),
    ]
}

fn pick_delta() -> impl Strategy<Value = i64> {
    prop_oneof![
        5 => -8i64..=8,
        2 => -10_000i64..=10_000,
        2 => any::<i64>(),
        1 => select(vec![
            i64::MIN,
            i64::MIN + 1,
            i64::MAX,
            i64::MAX - 1,
            0,
            1,
            -1,
            i64::from(u32::MAX),
            i64::from(u32::MAX) + 1,
        ]),
    ]
}

fn pick_max() -> impl Strategy<Value = Option<i64>> {
    prop_oneof![
        4 => Just(None),
        3 => (0i64..=32).prop_map(Some),
        1 => select(vec![
            -1_i64,
            i64::MIN,
            0,
            i64::from(u32::MAX),
            i64::from(u32::MAX) + 1,
            i64::MAX,
        ])
        .prop_map(Some),
        2 => any::<i64>().prop_map(Some),
    ]
}
