use cucumber::{given, then};
use spookery_engine::entity::{QueryFilter, With, Without};
use spookery_engine::testing as support;
use spookery_engine::{component, ecs, Meter, Save};

use crate::World;

/// The ids of the entities that hold a meter and pass `F`, in id order, joined by spaces.
fn list_meter_holder_ids<F: QueryFilter<Save>>(ecs_world: &ecs::World<Save>) -> String {
    let meter_holders = ecs_world.reader().query_filtered::<&Meter, F>();
    let entity_ids: Vec<String> = (meter_holders.iter())
        .map(|(entity_id, _)| entity_id.to_string())
        .collect();
    entity_ids.join(" ")
}

#[given(
    expr = "the docks pack, where the seven actors hold a control type, harbormouse and the Docks Shop hold items, and all eight hold meters"
)]
fn the_docks_pack_with_mixed_components(world: &mut World) {
    world.pack = Some(support::copy_pack("docks", "query-filters"));
}

#[then(expr = "the meter holders that pass {} are {string}")]
fn the_meter_holders_that_pass_are(world: &mut World, filter: String, entity_ids: String) {
    let session = spookery_engine::peek(world.pack()).unwrap_or_else(|err| panic!("open: {err}"));
    let ecs_world = session.world();
    let passing_ids = match filter.as_str() {
        "With<ControlType>" => list_meter_holder_ids::<With<component::ControlType>>(ecs_world),
        "Without<ControlType>" => {
            list_meter_holder_ids::<Without<component::ControlType>>(ecs_world)
        }
        "With<Item>" => list_meter_holder_ids::<With<component::Item>>(ecs_world),
        "(With<ControlType>, Without<Item>)" => list_meter_holder_ids::<(
            With<component::ControlType>,
            Without<component::Item>,
        )>(ecs_world),
        _ => panic!("no filter {filter}"),
    };
    assert_eq!(passing_ids, entity_ids);
}
