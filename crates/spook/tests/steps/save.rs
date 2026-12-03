//! Steps that read the save a pack copy holds: round index, world time, positions and flags.

use std::path::Path;

use cucumber::{given, then};
use spookery_engine::testing::{read_position_text, replay_world};
use spookery_engine::{component, ecs, entity, Save};

use super::host;
use crate::support;
use crate::World;

/// The world owns the pack lock, so the caller writes while holding it.
pub(crate) fn open(pack: &Path) -> spookery_engine::Session {
    let lock = spookery_engine::lock::take(pack).unwrap();
    spookery_engine::startup::resume(pack, lock)
        .unwrap_or_else(|err| {
            panic!(
                "open {}: {}",
                err.as_str(),
                spookery_engine::check::run(pack)
                    .iter()
                    .map(|diagnostic| diagnostic.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        })
        .0
}

/// The flags `actor_id` holds, in id order.
pub(crate) fn read_flags(world: &ecs::World<Save>, actor_id: &str) -> Vec<String> {
    let entity_id = entity::Id::Actor(actor_id.into());
    let flags = world.reader().get::<component::Flag>(&entity_id);
    flags.iter().map(|(flag, ())| flag.to_string()).collect()
}

/// The id of the cast member or place in `defs` whose name is `text`; any other text, such as
/// an id or an exit address, as written.
pub(crate) fn resolve_id(defs: &spookery_engine::testing::PackDefs, text: &str) -> String {
    let cast = defs.cast.keys().map(spookery_engine::ActorId::as_str);
    let mut ids = cast.chain(defs.places.keys().map(spookery_engine::PlaceId::as_str));
    let named = ids.find(|id| defs.get_name(id) == Some(text));
    named.unwrap_or(text).to_string()
}

#[then(expr = "round index is {int}")]
fn round_index_is(world: &mut World, round_index: u64) {
    assert_eq!(
        replay_world(host::find_pack(world)).round_index,
        round_index
    );
}

#[then(expr = "world_time is {int}")]
fn world_time_is(world: &mut World, world_time_ticks: u64) {
    assert_eq!(
        replay_world(host::find_pack(world)).world_time,
        world_time_ticks
    );
}

#[given(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<place>\S+|"[^"]+")$"#)]
#[then(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<place>\S+|"[^"]+")$"#)]
fn is_in(world: &mut World, actor: String, place: String) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let [actor_id, place_id] =
        [&actor, &place].map(|text| resolve_id(&defs, text.trim_matches('"')));
    assert_eq!(read_position_text(&now, &actor_id), place_id);
}

#[then(regex = r"^(?P<actor>\S+) (?P<has>has|does not have) flag (?P<flag>\S+)$")]
fn has_flag(world: &mut World, actor: String, has: String, flag: String) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let actor_id = resolve_id(&defs, &actor);
    let flags = read_flags(&now, &actor_id);
    assert_eq!(flags.contains(&flag), has == "has", "{actor_id}: {flags:?}");
}
