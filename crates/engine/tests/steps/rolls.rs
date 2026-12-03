//! Each roll's own seed and dice, and the `do:` effects and outcome lists an attempt plays.

use std::fs;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when};
use spookery_engine::testing::{self as support, match_save_to_pack, replay_world, resume, roll};
use spookery_engine::{self as engine, component, ecs, entity, Save};

use super::round_play::{build_intent, count_rolled_reports, run_queued};
use crate::{build_rowan_presence, World};

#[given(expr = "a round where Harbormouse rolls exert")]
fn a_round_where_harbormouse_rolls_exert(world: &mut World) {
    let clean_pack = support::copy_pack("docks", "harbormouse-exert");
    let alone_pack = support::create_fresh_dir("harbormouse-alone");
    support::copy_dir(&clean_pack, &alone_pack);
    let exert = roll_as_harbormouse(&alone_pack, false);
    let _ = fs::remove_dir_all(alone_pack);
    world.exert_rolls.push(exert);
    world.pack = Some(clean_pack);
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
    world.rowan_roll_count = count_rolled_reports(&output.reports, "rowan");
    world.pack = Some(pack);
}

#[then(expr = "all ten roll and none is refused")]
fn all_ten_roll_and_none_is_refused(world: &mut World) {
    assert_eq!(world.refusals, "");
    assert_eq!(world.rowan_roll_count, 10);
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
    let docks_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/packs/docks");
    for label in ["fresh-a", "fresh-b"] {
        let pack = support::create_fresh_dir(label);
        support::copy_dir(&docks_dir, &pack);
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
fn each_strike_rolls_once_against_success_at(world: &mut World, success_at: i64) {
    let pack = world.pack.as_ref().unwrap();
    assert_eq!(world.strike_rolls.len(), 2, "{:?}", world.strike_rolls);
    for actor_id in ["harbormouse", "briar"] {
        let strike = find_strike(&world.strike_rolls, actor_id);
        assert_eq!(
            strike.total,
            derive_first_strike_total(pack, actor_id),
            "{actor_id} did not roll its own first key"
        );
        assert_eq!(
            strike.success_at, success_at,
            "{actor_id}'s strike took another success_at"
        );
    }
}

/// The roll `actor_id` struck with among `strikes`.
fn find_strike<'a>(
    strikes: &'a [(String, spookery_protocol::Roll)],
    actor_id: &str,
) -> &'a spookery_protocol::Roll {
    let strike = strikes
        .iter()
        .find(|(striker_id, _)| striker_id == actor_id);
    let (_, roll) = strike.unwrap_or_else(|| panic!("no roll for {actor_id} in {strikes:?}"));
    roll
}

/// The total of `actor_id`'s first strike key this round: the docks strike's `1d20 + self.might`.
fn derive_first_strike_total(pack: &Path, actor_id: &str) -> i64 {
    let session = spookery_engine::startup::peek(pack).unwrap_or_else(|err| panic!("open: {err}"));
    let def = session.defs().meters.get("might").unwrap();
    let entity_id = entity::Id::Actor(actor_id.into());
    let meter = session
        .world()
        .reader()
        .get::<component::Meter>(&entity_id)
        .get("might")
        .unwrap_or_else(|| panic!("missing {actor_id}'s might"));
    let might = (meter.base + meter.offset).clamp(def.min, def.max);
    let faces = roll::read_faces(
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
    i64::from(faces[0]) + might
}

fn roll_as_harbormouse(pack: &Path, queue_briar_strike_first: bool) -> (String, i64) {
    let mut intents = Vec::new();
    if queue_briar_strike_first {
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

/// One round in which Rowan marks Mira: the shape of the mark rule, and what the round left.
#[derive(Debug)]
pub struct MarkPlay {
    /// Whether the rule flags through `success:` and `miss:` lists rather than its `do:` list.
    pub outcome_lists: bool,
    pub success_at: i64,
    /// The flags Mira holds after the round.
    pub mira_flags: Vec<String>,
    /// The world time after the round.
    pub world_time: u64,
}

fn read_flags(ecs_world: &ecs::World<Save>, actor_id: &str) -> Vec<String> {
    let entity_id = entity::Id::Actor(actor_id.into());
    assert!(
        ecs_world.reader().contains(&entity_id),
        "{actor_id} missing"
    );
    let flags = ecs_world.reader().get::<component::Flag>(&entity_id);
    flags
        .iter()
        .map(|(flag_id, ())| flag_id.to_string())
        .collect()
}

fn put_mira_in_the_shop(pack: &Path) {
    support::edit_save(pack, |writer| {
        writer
            .get_mut::<component::Position>(&entity::Id::Actor("mira".into()))
            .set("docks_shop")
            .unwrap();
    });
}

/// Rowan marks Mira, and the session plays.
fn play_mark(pack: &Path) -> ecs::World<Save> {
    let mut session = resume(pack);
    let last_round_at = session.world().last_round_at.clone();
    session
        .queue_player_verb(
            &build_rowan_presence(),
            &"rowan".into(),
            "mark",
            Some("mira"),
        )
        .unwrap();
    session
        .commit_then_fast_forward(&build_rowan_presence(), &last_round_at)
        .unwrap();
    replay_world(pack)
}

/// The `mark` rule against `success_at`: flagging `marked` from its `do:` list, or, with
/// `outcome_lists`, `marked` from its `success:` list and `missed` from its `miss:` list.
fn build_mark_rule(outcome_lists: bool, success_at: i64) -> String {
    let flag = |flag_id| {
        format!(
            "      - flag:\n          of: target\n          id: {flag_id}\n          value: true\n"
        )
    };
    let effects = if outcome_lists {
        format!(
            "    success:\n{}    miss:\n{}",
            flag("marked"),
            flag("missed")
        )
    } else {
        format!("    do:\n{}", flag("marked"))
    };
    format!(
        "\n  - id: mark\n    when:\n      verb: mark\n      target: actor\n    attempt:\n      total: 2d6 + self.vigor\n      success_at: {success_at}\n{effects}",
    )
}

/// Rowan marks Mira once with each shape of the `mark` rule: its `do:` list, then its outcome
/// lists, each against success_at 0 and 14.
#[when(expr = "Rowan's marks at Mira are played")]
fn rowans_marks_at_mira_are_played(world: &mut World) {
    for (outcome_lists, success_at) in [(false, 0), (false, 14), (true, 0), (true, 14)] {
        let pack = support::copy_pack("docks", &format!("mark-{outcome_lists}-{success_at}"));
        support::append(
            &pack.join("rules/verbs.yaml"),
            &build_mark_rule(outcome_lists, success_at),
        );
        put_mira_in_the_shop(&pack);
        match_save_to_pack(&pack);
        let ecs_world = play_mark(&pack);
        world.mark_plays.push(MarkPlay {
            outcome_lists,
            success_at,
            mira_flags: read_flags(&ecs_world, "mira"),
            world_time: ecs_world.world_time,
        });
        world.copies.push(pack);
    }
}

/// The flags Mira holds after the mark with the given rule shape and success_at.
fn find_mira_flags(world: &World, outcome_lists: bool, success_at: i64) -> &[String] {
    let play = (world.mark_plays.iter())
        .find(|play| play.outcome_lists == outcome_lists && play.success_at == success_at);
    let play = play.unwrap_or_else(|| panic!("no such mark: {:?}", world.mark_plays));
    &play.mira_flags
}

#[then(expr = "with a do: list, Mira is flagged {word} at success_at {int} and at {int}")]
fn the_do_list_flags_mira(
    world: &mut World,
    flag_id: String,
    low_success_at: i64,
    high_success_at: i64,
) {
    for success_at in [low_success_at, high_success_at] {
        assert_eq!(
            find_mira_flags(world, false, success_at),
            [flag_id.as_str()]
        );
    }
}

#[then(
    expr = "with success: and miss: lists, Mira is flagged {word} at success_at {int} and {word} at {int}"
)]
fn the_outcome_lists_flag_mira(
    world: &mut World,
    success_flag_id: String,
    low_success_at: i64,
    miss_flag_id: String,
    high_success_at: i64,
) {
    let flags = find_mira_flags(world, true, low_success_at);
    assert_eq!(flags, [success_flag_id.as_str()]);
    let flags = find_mira_flags(world, true, high_success_at);
    assert_eq!(flags, [miss_flag_id.as_str()]);
}

#[then(expr = "each mark's round ends at world_time {int}")]
fn each_marks_round_ends_at(world: &mut World, world_time: u64) {
    for play in &world.mark_plays {
        assert_eq!(play.world_time, world_time, "{play:?}");
    }
}
