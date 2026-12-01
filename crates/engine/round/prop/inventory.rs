//! The scenario this property checks:
//!
//! ```gherkin
//! Feature: Inventory never goes negative
//!
//!   Scenario: Random item changes never leave a negative count
//!     Given the docks pack
//!     When random item effects are applied to an actor or a place
//!     Then no count is negative
//!     And a refused effect leaves the save unchanged
//!     And a positive add never leaves a count above that effect's max
//!     And taking away more than the count is refused
//! ```
//!
//! Deterministic in CI: 64 cases, seed `0x0018_0018`, no failure file.

use crate::ecs::{self, component};
use crate::entity;
use crate::intent::{self, Intent, Source, Target};
use crate::pack_defs::entity::{ActorId, PlaceId};
use crate::pack_defs::PackDefs;
use crate::rules::effect::{self, Effect};
use crate::session;
use crate::store::save;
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
    let session = session::Session::open(&pack.0).expect("docks pack opens");
    let actor_ids: Vec<ActorId> = session
        .world()
        .actors()
        .query::<ActorId>()
        .iter()
        .cloned()
        .collect();
    let place_ids: Vec<PlaceId> = session.defs().places.keys().cloned().collect();
    assert!(
        actor_ids.len() >= 2 && !place_ids.is_empty(),
        "the pack needs actors and places to shift"
    );
    let mut runner = TestRunner::new(build_runner_config());
    let strategy = pick_changes(&actor_ids, &place_ids);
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
    let nobody = ecs::Presence::default();
    let defs = session.defs();
    let mut world = parse_world(start_save);
    let budget = &defs.budget;
    world.open_round(budget.max_state_keys_mutated, budget.max_memory_writes);
    let intent = build_npc_intent();
    for step in steps {
        let before = save::emit(&world).expect("the save writes");
        let known = is_known_entity(defs, &world, &step.entity_id);
        let count = count_of(&world, &step.entity_id, &step.id);
        let outcome = build_item_effect(step).apply(defs, &mut world, &nobody, &intent);
        assert_no_stored_zero(&world)?;
        if !known {
            if outcome.is_ok() {
                return fail("an unknown entity accepted an item effect");
            }
            assert_same_save(&world, &before)?;
            continue;
        }
        if outcome.is_err() {
            assert_same_save(&world, &before)?;
            continue;
        }
        let got = count_of(&world, &step.entity_id, &step.id);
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

fn assert_same_save(world: &ecs::World, before: &str) -> Result<(), TestCaseError> {
    if save::emit(world).as_deref() == Ok(before) {
        Ok(())
    } else {
        fail("a refused item effect changed the save")
    }
}

/// A stored count is a `u32`, so it cannot be negative. A count of 0 is omitted.
fn assert_no_stored_zero(world: &ecs::World) -> Result<(), TestCaseError> {
    let actor_items = world.actors().query::<&component::Item>();
    for (actor_id, item_id, count) in actor_items.iter().flat_map(|entry| entry.iter_with_id()) {
        if *count == 0 {
            return fail(format!("{actor_id} stores a zero count of {item_id}"));
        }
    }
    let place_items = world.places().query::<&component::Item>();
    for (place_id, item_id, count) in place_items.iter().flat_map(|entry| entry.iter_with_id()) {
        if *count == 0 {
            return fail(format!("{place_id} stores a zero count of {item_id}"));
        }
    }
    Ok(())
}

fn is_known_entity(defs: &PackDefs, world: &ecs::World, entity_id: &entity::Id) -> bool {
    match entity_id {
        entity::Id::Actor(id) => world.actors().contains(id),
        entity::Id::Place(id) => defs.places.contains_key(id),
        entity::Id::Path(_) | entity::Id::Story(_) | entity::Id::Global => false,
    }
}

fn count_of(world: &ecs::World, entity_id: &entity::Id, id: &str) -> u32 {
    match entity_id {
        entity::Id::Actor(actor_id) => world
            .actors()
            .get::<component::Item>(actor_id)
            .get(id)
            .copied()
            .unwrap_or(0),
        entity::Id::Place(place_id) => world
            .places()
            .get::<component::Item>(place_id)
            .get(id)
            .copied()
            .unwrap_or(0),
        entity::Id::Path(_) | entity::Id::Story(_) | entity::Id::Global => 0,
    }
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
    let (actor_id, place_id) = match &step.entity_id {
        entity::Id::Actor(id) => (Some(id.clone()), None),
        entity::Id::Place(id) => (None, Some(id.clone())),
        entity::Id::Path(_) | entity::Id::Story(_) | entity::Id::Global => (None, None),
    };
    Effect {
        kind: effect::Kind::Item {
            actor_id,
            place_id,
            id: step.id.clone(),
            delta: step.delta,
            max: step.max,
        },
        actor_id: Some("mira".into()),
        intent_id: "shift-item".to_string(),
    }
}

/// Two actors, every place, and three item ids stay under `max_state_keys_mutated`.
/// A budget miss is the round's rollback, not a count change this property watches.
fn pick_changes(actors: &[ActorId], places: &[PlaceId]) -> impl Strategy<Value = Vec<ItemChange>> {
    prop::collection::vec(
        (
            pick_entity(actors, places),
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

fn pick_entity(actors: &[ActorId], places: &[PlaceId]) -> impl Strategy<Value = entity::Id> {
    let mut known = Vec::new();
    for id in actors.iter().take(2) {
        known.push(entity::Id::Actor(id.clone()));
    }
    for id in places {
        known.push(entity::Id::Place(id.clone()));
    }
    prop_oneof![
        8 => select(known),
        1 => Just(entity::Id::Actor("nobody".into())),
        1 => Just(entity::Id::Place("nowhere".into())),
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
