//! Steps that read the save a pack copy holds: round index, world time, positions and flags.

use std::path::Path;

use cucumber::{given, then};
use spookery_engine::testing::{read_act, read_area_id, replay_world};

use super::host;
use crate::support;
use crate::World;

/// The world owns the pack lock, so the caller writes while holding it.
pub(crate) fn open(pack: &Path) -> spookery_engine::Session {
    let lock = spookery_engine::lock::take(pack).unwrap();
    spookery_engine::startup::resume(pack, lock).unwrap_or_else(|err| {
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
}

#[then(expr = "round index is {int}")]
fn round_index_is(world: &mut World, round_index: u64) {
    assert_eq!(
        replay_world(host::find_pack(world)).round_index,
        round_index
    );
}

#[then(expr = "{word} has run no verb")]
fn an_actor_has_run_no_verb(world: &mut World, actor_id: String) {
    let now = replay_world(host::find_pack(world));
    assert_eq!(read_act(&now, &actor_id).last_act_round, 0);
}

#[then(expr = "world_time is {int}")]
fn world_time_is(world: &mut World, world_time_ticks: u64) {
    assert_eq!(
        replay_world(host::find_pack(world)).world_time,
        world_time_ticks
    );
}

#[given(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<area>\S+|"[^"]+")$"#)]
#[then(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<area>\S+|"[^"]+")$"#)]
fn is_in(world: &mut World, actor: String, area: String) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let [actor_id, area_id] =
        [&actor, &area].map(|text| support::resolve_id(&defs, text.trim_matches('"')));
    assert_eq!(read_area_id(&now, &actor_id), area_id);
}

#[then(regex = r"^(?P<actor>\S+) (?P<has>has|does not have) flag (?P<flag>\S+)$")]
fn has_flag(world: &mut World, actor: String, has: String, flag: String) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let actor_id = support::resolve_id(&defs, &actor);
    let flags = support::read_flags(&now, &actor_id);
    assert_eq!(flags.contains(&flag), has == "has", "{actor_id}: {flags:?}");
}

#[then(expr = "the host status shows no queued verb")]
async fn the_host_status_shows_no_queued_verb(world: &mut World) {
    let payload = host::read_status(world).await;
    assert_eq!(payload["queued"], serde_json::json!([]), "{payload}");
}
