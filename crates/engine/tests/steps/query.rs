use cucumber::{given, then};
use spookery_engine::entity::{self, QueryFilter, With, Without};
use spookery_engine::testing as support;
use spookery_engine::{component, ecs, Meter, Save};

use crate::World;

/// What a meter query filtered by one filter shows: the ids it walks, and whether it contains
/// each id it was asked about.
struct FilteredMeters {
    passing_ids: String,
    contains: Vec<bool>,
}

/// The meter holders that pass `F`, in id order and joined by spaces, and whether the query
/// contains each of `entity_ids`.
fn read_filtered_meters<F: QueryFilter<Save>>(
    ecs_world: &ecs::World<Save>,
    entity_ids: &[entity::Id],
) -> FilteredMeters {
    let meter_holders = ecs_world.reader().query_filtered::<&Meter, F>();
    let passing_ids: Vec<String> = (meter_holders.iter())
        .map(|(entity_id, _)| entity_id.to_string())
        .collect();
    FilteredMeters {
        passing_ids: passing_ids.join(" "),
        contains: (entity_ids.iter())
            .map(|entity_id| meter_holders.contains(entity_id))
            .collect(),
    }
}

/// The meter query of the docks pack filtered by `filter`, as the feature spells it.
fn read_docks_meters(world: &World, filter: &str, entity_ids: &[entity::Id]) -> FilteredMeters {
    let session = spookery_engine::peek(world.pack()).unwrap_or_else(|err| panic!("open: {err}"));
    let ecs_world = session.world();
    match filter {
        "With<ControlType>" => {
            read_filtered_meters::<With<component::ControlType>>(ecs_world, entity_ids)
        }
        "Without<ControlType>" => {
            read_filtered_meters::<Without<component::ControlType>>(ecs_world, entity_ids)
        }
        "With<Item>" => read_filtered_meters::<With<component::Item>>(ecs_world, entity_ids),
        "(With<ControlType>, Without<Item>)" => read_filtered_meters::<(
            With<component::ControlType>,
            Without<component::Item>,
        )>(ecs_world, entity_ids),
        _ => panic!("no filter {filter}"),
    }
}

#[given(
    expr = "the docks pack, where the seven actors hold a control type, harbormouse holds an item, and all seven and the Docks Shop hold meters"
)]
fn the_docks_pack_with_mixed_components(world: &mut World) {
    world.pack = Some(support::copy_pack("docks", "query-filters"));
}

#[then(expr = "the meter holders that pass {} are {string}")]
fn the_meter_holders_that_pass_are(world: &mut World, filter: String, entity_ids: String) {
    assert_eq!(
        read_docks_meters(world, &filter, &[]).passing_ids,
        entity_ids
    );
}

#[then(expr = "the meter query filtered by {} contains {word} but not {word}")]
fn the_filtered_meters_contain_but_not(
    world: &mut World,
    filter: String,
    kept_id: String,
    dropped_id: String,
) {
    let entity_ids = [&kept_id, &dropped_id]
        .map(|text| entity::Id::parse(text).unwrap_or_else(|| panic!("no entity id in {text:?}")));
    let contains = read_docks_meters(world, &filter, &entity_ids).contains;
    assert_eq!(contains, [true, false], "contains {kept_id}, {dropped_id}");
}
