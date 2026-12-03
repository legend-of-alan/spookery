//! Each roll's own seed and dice, and the effect rows and outcome lists an attempt plays.

use std::fs;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when};
use spookery_engine::testing::{self as support, match_save_to_pack, replay_world, resume, roll};
use spookery_engine::{self as engine, component, ecs, entity, Save};

use super::round_play::{build_intent, run_queued};
use crate::{build_rowan_presence, World};

#[given(expr = "a round where Harbormouse rolls exert")]
fn a_round_where_harbormouse_rolls_exert(world: &mut World) {
    let clean = support::copy_pack("docks", "harbormouse-exert");
    let played = support::create_fresh_dir("harbormouse-alone");
    support::copy_dir(&clean, &played);
    let exert = roll_as_harbormouse(&played, false);
    let _ = fs::remove_dir_all(played);
    world.exert_rolls.push(exert);
    world.pack = Some(clean);
}

#[when(expr = "the same round is played again with an extra unrelated NPC roll queued first")]
fn the_same_round_is_played_again_with_an_extra_roll(world: &mut World) {
    let pack = world.pack.as_ref().unwrap().clone();
    world.exert_rolls.push(roll_as_harbormouse(&pack, true));
}

#[then(expr = "Harbormouse's faces and total are identical")]
fn harbormouses_faces_and_total_are_identical(world: &mut World) {
    let [alone, after_extra] = world.exert_rolls.as_slice() else {
        panic!("{:?}", world.exert_rolls);
    };
    assert_eq!(after_extra, alone);
}

#[given(expr = "ten rolling intents in one round")]
fn ten_rolling_intents_in_one_round(world: &mut World) {
    let pack = support::copy_pack("docks", "ten-dice");
    let intents = (0..10)
        .map(|index| build_intent(&format!("exert-{index}"), "rowan", "exert", None))
        .collect();
    let (_state, output) = run_queued(&pack, &[], intents);
    world.refusals = super::round_play::list_refusals(&output.reports);
    world.count = count_rolled_reports(&output.reports, "rowan");
    world.pack = Some(pack);
}

#[then(expr = "all ten roll and none is refused")]
fn all_ten_roll_and_none_is_refused(world: &mut World) {
    assert_eq!(world.refusals, "");
    assert_eq!(world.count, 10);
}

#[given(expr = "a played d20 strike")]
fn a_played_d20_strike(world: &mut World) {
    let pack = support::copy_pack("docks", "d20-strike");
    let intents = vec![build_intent(
        "strike-harbormouse",
        "harbormouse",
        "strike",
        Some("briar"),
    )];
    run_queued(&pack, &[], intents);
    world.pack = Some(pack);
}

#[then(expr = "spook verify passes and re-derives every roll")]
fn spook_verify_passes_and_re_derives_every_roll(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    spookery_engine::verification::run(pack, None).expect("verify");
}

#[given(expr = "two fresh copies of the docks pack as shipped")]
fn two_fresh_copies_of_the_docks_pack_as_shipped(world: &mut World) {
    let shipped = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/packs/docks");
    for label in ["fresh-a", "fresh-b"] {
        let pack = support::create_fresh_dir(label);
        support::copy_dir(&shipped, &pack);
        world.copies.push(pack);
    }
}

#[when(expr = "one round is played on each")]
fn one_round_is_played_on_each(world: &mut World) {
    for pack in &world.copies {
        run_queued(
            pack,
            &[],
            vec![build_intent("exert", "rowan", "exert", None)],
        );
    }
}

#[then(expr = "the two saves hold different seeds")]
fn the_two_saves_hold_different_seeds(world: &mut World) {
    let seeds: Vec<String> = world
        .copies
        .iter()
        .map(|pack| read_saved_seed(pack))
        .collect();
    assert!(seeds.iter().all(|seed| !seed.is_empty()), "{seeds:?}");
    assert_ne!(seeds[0], seeds[1]);
}

#[then(expr = "spook verify passes on each")]
fn spook_verify_passes_on_each(world: &mut World) {
    for pack in &world.copies {
        spookery_engine::verification::run(pack, None)
            .unwrap_or_else(|err| panic!("verify {}: {err:?}", pack.display()));
    }
}

fn read_saved_seed(pack: &Path) -> String {
    let text = fs::read_to_string(pack.join("state/save.yaml")).unwrap();
    spookery_engine::parse_save(&text).unwrap().seed
}

#[when(expr = "Harbormouse and Briar strike each other")]
fn harbormouse_and_briar_strike_each_other(world: &mut World) {
    let pack = support::copy_pack("docks", "mutual-strike");
    let (_state, output) = run_queued(
        &pack,
        &[],
        vec![
            build_intent("harbormouse-strike", "harbormouse", "strike", Some("briar")),
            build_intent("briar-strike", "briar", "strike", Some("harbormouse")),
        ],
    );
    world.pack = Some(pack);
    world.strike_rolls = (output.reports.into_iter())
        .filter_map(|report| match report {
            engine::roll::Report::Rolled { actor_id, roll } => Some((actor_id.to_string(), roll)),
            engine::roll::Report::Refused { .. } => None,
        })
        .collect();
}

#[then(expr = "each strike rolls once against success_at {int}")]
fn each_strike_rolls_once_against_success_at(world: &mut World, expected: i64) {
    let pack = world.pack.as_ref().unwrap();
    assert_eq!(world.strike_rolls.len(), 2, "{:?}", world.strike_rolls);
    for actor_id in ["harbormouse", "briar"] {
        let strike = find_strike(&world.strike_rolls, actor_id);
        assert_eq!(
            strike.total,
            derive_first_strike(pack, actor_id),
            "{actor_id} did not roll its own first key"
        );
        assert_eq!(
            strike.success_at, expected,
            "{actor_id}'s strike took another bar"
        );
    }
}

/// How many rolls `reports` holds for `actor`.
pub(crate) fn count_rolled_reports(reports: &[engine::roll::Report], actor: &str) -> usize {
    let rolled = |report: &&engine::roll::Report| matches!(report, engine::roll::Report::Rolled { actor_id, .. } if actor_id == actor);
    reports.iter().filter(rolled).count()
}

/// The roll `actor` struck with among `strikes`.
fn find_strike<'a>(
    strikes: &'a [(String, spookery_protocol::Roll)],
    actor: &str,
) -> &'a spookery_protocol::Roll {
    let strike = strikes.iter().find(|(actor_id, _)| actor_id == actor);
    let (_, roll) = strike.unwrap_or_else(|| panic!("no roll for {actor} in {strikes:?}"));
    roll
}

/// The total of `actor_id`'s first strike key this round: the docks strike's `1d20 + self.might`.
fn derive_first_strike(pack: &Path, actor_id: &str) -> i64 {
    let session = spookery_engine::startup::peek(pack).unwrap_or_else(|err| panic!("open: {err}"));
    let def = session.defs().meters.get("might").unwrap();
    let actor = entity::Id::Actor(actor_id.into());
    let meter = session
        .world()
        .reader()
        .get::<component::Meter>(&actor)
        .get("might")
        .unwrap_or_else(|| panic!("missing {actor_id}'s might"));
    let stat = (meter.base + meter.offset).clamp(def.min, def.max);
    let rolled = roll::read_faces(
        &roll::Key {
            seed: session.world().seed.clone(),
            round_index: session.world().round_index,
            rule_id: "verb:strike".to_string(),
            subject_id: Some(actor_id.into()),
            index: 0,
        },
        0,
        1,
        20,
    )
    .unwrap_or_else(|err| panic!("roll: {err}"));
    i64::from(rolled[0]) + stat
}

fn roll_as_harbormouse(pack: &Path, extra_first: bool) -> (String, i64) {
    let mut intents = Vec::new();
    if extra_first {
        intents.push(build_intent(
            "briar-strike",
            "briar",
            "strike",
            Some("harbormouse"),
        ));
    }
    intents.push(build_intent(
        "harbormouse-exert",
        "harbormouse",
        "exert",
        None,
    ));
    let (_state, output) = run_queued(pack, &[], intents);
    let total = output.reports.into_iter().find_map(|report| match report {
        engine::roll::Report::Rolled { actor_id, roll } if actor_id == *"harbormouse" => {
            Some(roll.total)
        }
        _ => None,
    });
    let total = total.unwrap_or_else(|| panic!("Harbormouse did not roll"));
    let exert_line = (output.dice.iter())
        .find(|line| line.starts_with("2d6 "))
        .unwrap_or_else(|| panic!("no exert dice line: {:?}", output.dice));
    (exert_line.to_string(), total)
}

fn read_flags(world: &ecs::World<Save>, id: &str) -> Vec<String> {
    assert!(
        world.reader().contains(&entity::Id::Actor(id.into())),
        "{id} missing"
    );
    let id = entity::Id::Actor(id.into());
    let flags = world.reader().get::<component::Flag>(&id);
    flags.iter().map(|(flag, ())| flag.to_string()).collect()
}

fn put_mira_in_the_shop(pack: &Path) {
    let now_path = pack.join("state/save.yaml");
    let save = spookery_engine::parse_save(&fs::read_to_string(&now_path).unwrap()).unwrap();
    let mut world = ecs::World::new(save);
    world
        .writer()
        .get_mut::<component::Position>(&entity::Id::Actor("mira".into()))
        .set("docks_shop")
        .unwrap();
    support::write_save(pack, &world);
}

fn play_mark(pack: &Path) -> ecs::World<Save> {
    let mut opened = resume(pack);
    let wall = opened.world().last_round_at.clone();
    opened
        .queue_player_verb(
            &build_rowan_presence(),
            &"rowan".into(),
            "mark",
            Some("mira"),
        )
        .unwrap();
    let played = opened
        .commit_then_fast_forward(&build_rowan_presence(), &wall)
        .unwrap();
    assert!(!played.is_empty(), "mark mira did not commit");
    replay_world(pack)
}

fn effects_run_on_both_outcomes_and_lists_run_on_one() {
    for (label, difficulty, success) in [("effects-pass", 0, true), ("effects-fail", 14, false)] {
        let pack = support::copy_pack("docks", label);
        let mut verbs = fs::read_to_string(pack.join("rules/verbs.yaml")).unwrap();
        verbs.push_str(&format!(
            "\n  - id: mark\n    when:\n      verb: mark\n      target: actor\n    attempt:\n      total: 2d6 + self.vigor\n      success_at: {difficulty}\n    do:\n      - flag:\n          of: target\n          id: marked\n          value: true\n",
        ));
        fs::write(pack.join("rules/verbs.yaml"), verbs).unwrap();
        put_mira_in_the_shop(&pack);
        match_save_to_pack(&pack);
        let world = play_mark(&pack);
        assert_eq!(world.world_time, 1085);
        assert_eq!(
            read_flags(&world, "mira"),
            vec!["marked".to_string()],
            "{label} success {success}"
        );
        let _ = fs::remove_dir_all(&pack);
    }

    for (label, difficulty, flag) in [("lists-pass", 0, "marked"), ("lists-fail", 14, "missed")] {
        let pack = support::copy_pack("docks", label);
        let mut verbs = fs::read_to_string(pack.join("rules/verbs.yaml")).unwrap();
        verbs.push_str(&format!(
            "\n  - id: mark\n    when:\n      verb: mark\n      target: actor\n    attempt:\n      total: 2d6 + self.vigor\n      success_at: {difficulty}\n    success:\n      - flag:\n          of: target\n          id: marked\n          value: true\n    miss:\n      - flag:\n          of: target\n          id: missed\n          value: true\n",
        ));
        fs::write(pack.join("rules/verbs.yaml"), verbs).unwrap();
        put_mira_in_the_shop(&pack);
        match_save_to_pack(&pack);
        let world = play_mark(&pack);
        assert_eq!(
            read_flags(&world, "mira"),
            vec![flag.to_string()],
            "{label}"
        );
        assert_eq!(world.world_time, 1085);
        let _ = fs::remove_dir_all(&pack);
    }
}

#[when(expr = "effect rows and outcome lists are played")]
fn effect_rows_and_outcome_lists_are_played(_world: &mut World) {
    effects_run_on_both_outcomes_and_lists_run_on_one();
}
