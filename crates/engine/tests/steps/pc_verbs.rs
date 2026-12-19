//! A docks round plays a PC's verbs.

use cucumber::{given, then, when};
use spookery_engine::testing as support;
use spookery_engine::Presence;

use crate::World;

#[when(expr = "Harbormouse plays {string}")]
fn harbormouse_plays(world: &mut World, line: String) {
    commit_line(world, "harbormouse", &line);
}

#[given(regex = r#"^(?P<actor>\S+) is in (?P<place>\S+|"[^"]+")$"#)]
#[then(regex = r#"^(?P<actor>\S+) is in (?P<place>\S+|"[^"]+")$"#)]
fn is_in(world: &mut World, actor: String, place: String) {
    let pack = world.pack();
    let (defs, now) = (support::load_defs(pack), support::replay_world(pack));
    let [actor_id, place_id] =
        [&actor, &place].map(|text| support::resolve_id(&defs, text.trim_matches('"')));
    assert_eq!(support::read_position_text(&now, &actor_id), place_id);
}

#[then(expr = "the wait lands with nothing refused")]
fn the_wait_lands_with_nothing_refused(world: &mut World) {
    assert_eq!(world.refusals, "", "refused");
    let now = support::replay_world(world.pack());
    assert_eq!(support::read_act(&now, "harbormouse").last_act_round, 1);
}

fn commit_line(world: &mut World, actor: &str, line: &str) {
    let pack = world.pack();
    let lock = spookery_engine::lock::take(pack).unwrap();
    let mut session =
        spookery_engine::startup::resume(pack, lock).unwrap_or_else(|err| panic!("resume: {err}"));
    let presence = Presence {
        players: 1,
        actors_present: vec![actor.into()],
    };
    let (verb, target) = support::split_verb_and_target(line);
    session
        .queue_player_verb(&presence, &actor.into(), verb, target)
        .unwrap_or_else(|err| panic!("{line}: {}", err.code.as_str()));
    let outputs = session
        .commit_then_fast_forward(
            &presence,
            spookery_engine::testing::DOCKS_LAST_ROUND_UNIX_SECS,
        )
        .unwrap_or_else(|err| panic!("{line}: {err}"));
    let reports = outputs.iter().flat_map(|output| &output.reports);
    world.refusals = support::list_refusals(reports);
}
