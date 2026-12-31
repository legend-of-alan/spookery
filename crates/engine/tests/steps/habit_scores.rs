//! Which of an NPC's scored habits a round runs, and the NPC decisions a round tells of.

use cucumber::{given, then, when};

use spookery_engine::testing::{self as support, read_act, read_flags, replay_world, resume};
use spookery_engine::{component, entity, round, Presence, Session};

use super::rounds::build_intent;
use crate::{build_rowan_presence, World};

/// The flag that stops Mira's habits.
const OFF_DUTY_FLAG_ID: &str = "off_duty";

/// Each habit sets a flag with its own id on Mira. `first_factors` and
/// `second_factors` are the factors of each, joined by commas.
#[given(
    expr = "Mira's habits are {string} with the factors {string} and {string} with the factors {string}"
)]
fn miras_habits_are(
    world: &mut World,
    first_habit_id: String,
    first_factors: String,
    second_habit_id: String,
    second_factors: String,
) {
    let pack = support::copy_pack("docks", "scores");
    let habits = [
        (first_habit_id, first_factors),
        (second_habit_id, second_factors),
    ];
    let rules_yaml: String = habits
        .map(|(habit_id, factors)| {
            format!(
                "  - id: {habit_id}
    when: habit
    if: {{ flag: {{ of: self, id: {OFF_DUTY_FLAG_ID}, is: false }} }}
    factors: [{factors}]
    do: [flag: {{ of: self, id: {habit_id}, value: true }}]
"
            )
        })
        .concat();
    support::replace_habits(&pack, "mira", &rules_yaml);
    support::edit_save(&pack, |writer| {
        support::set_area(writer, "mira", "docks_shop");
    });
    world.pack = Some(pack);
}

#[given(regex = "^Mira (can|cannot) sweep and polish$")]
fn mira_can_sweep_and_polish(world: &mut World, can: String) {
    if can == "can" {
        return;
    }
    support::edit_save(world.pack(), |writer| {
        let mira = entity::Id::Actor("mira".into());
        let mut flags = writer.get_mut::<component::Flag>(&mira);
        flags.set(OFF_DUTY_FLAG_ID, true).unwrap();
    });
}

#[when(regex = "^a round runs with (Rowan beside Mira|Rowan elsewhere|nobody present)$")]
fn a_round_runs_with(world: &mut World, players: String) {
    if players == "Rowan elsewhere" {
        support::edit_save(world.pack(), |writer| {
            support::set_area(writer, "rowan", "docks_street");
        });
    }
    let presence = match players.as_str() {
        "nobody present" => Presence::default(),
        _ => build_rowan_presence(),
    };
    let output = run_round(&mut resume(world.pack()), &presence);
    world.is_engine_habits_only = output.is_engine_habits_only;
    world.npc_decisions = list_npc_decisions(&[output]);
}

#[given(regex = "^Rowan(?: has no modifier|'s modifier (ends in one tick))$")]
fn rowans_modifier(world: &mut World, end: String) {
    if end.is_empty() {
        return;
    }
    let pack = world.pack();
    let modifiers_yaml = "schema: modifiers\nmodifiers:\n  - { id: braced, meter: vigor }\n";
    std::fs::write(pack.join("rules/modifiers.yaml"), modifiers_yaml).unwrap();
    support::match_save_to_pack(pack);
    let meter_id = support::load_defs(pack).modifiers["braced"]
        .meter_id
        .clone();
    support::edit_save(pack, |writer| {
        let modifier = component::Modifier {
            meter_id,
            until: writer.world_time + 1,
            max_ticks: 1,
            stacks: vec![1],
        };
        let rowan = entity::Id::Actor("rowan".into());
        let mut modifiers = writer.get_mut::<component::Modifier>(&rowan);
        modifiers.set("braced", Some(modifier)).unwrap();
    });
}

#[then(regex = "^the round (says|does not say) that habits did all of it$")]
fn the_round_says_habits_did_all(world: &mut World, claim: String) {
    assert_eq!(world.is_engine_habits_only, claim == "says");
}

fn run_round(session: &mut Session, presence: &Presence) -> round::Output {
    session
        .commit_round(presence)
        .unwrap_or_else(|err| panic!("round: {err}"))
}

/// Each NPC decision `outputs` tell of, as `World::npc_decisions` writes it.
fn list_npc_decisions(outputs: &[round::Output]) -> Vec<String> {
    let decisions = outputs.iter().flat_map(|output| &output.npc_decisions);
    decisions
        .map(|decision| {
            let decision = serde_json::to_value(&decision.npc_decision).unwrap();
            let mut words = vec![
                decision["actor"].as_str().unwrap().to_string(),
                decision["area"].as_str().unwrap().to_string(),
                decision["reason"].as_str().unwrap().to_string(),
            ];
            for top_habit in decision["top_habits"].as_array().into_iter().flatten() {
                words.push(top_habit["habit"].as_str().unwrap().to_string());
                words.push(top_habit["score"].to_string());
            }
            words.join(" ")
        })
        .collect()
}

#[then(expr = "Mira ran {string}")]
fn mira_ran(world: &mut World, habit_id: String) {
    assert_eq!(
        read_flags(&replay_world(world.pack()), "mira"),
        [habit_id.as_str()]
    );
}

#[then(expr = "the round tells of the NPC decision {string}")]
fn the_round_tells_of(world: &mut World, decision: String) {
    assert_eq!(world.npc_decisions.join(", "), decision);
}

#[when(expr = "a round runs twice from each of {int} seeds")]
fn a_round_runs_twice_from_each_seed(world: &mut World, seed_count: usize) {
    let pack = world.pack().to_path_buf();
    for seed_index in 0..seed_count {
        let flags_by_run = ["first", "second"].map(|run| {
            let copy = support::create_fresh_dir(&format!("seed-{seed_index}-{run}"));
            support::copy_dir(&pack, &copy);
            let save_text = std::fs::read_to_string(copy.join("state/save.yaml")).unwrap();
            let mut save = spookery_engine::parse_save(&save_text).unwrap();
            save.seed = format!("seed {seed_index}");
            support::write_save(&copy, &save);
            let output = run_round(&mut resume(&copy), &build_rowan_presence());
            let flags = read_flags(&replay_world(&copy), "mira").join(" ");
            world.copies.push(copy);
            let chosen_habit_id = output.npc_decisions[0].npc_decision.chosen_habit_id.clone();
            world.chosen_and_ran.push((chosen_habit_id, flags.clone()));
            flags
        });
        world.flags_by_seed.push(flags_by_run.to_vec());
    }
}

#[then(expr = "both runs from a seed ran the same habit, the one the round told of as chosen")]
fn both_runs_ran_the_same_habit(world: &mut World) {
    for flags_by_run in &world.flags_by_seed {
        assert_eq!(flags_by_run[0], flags_by_run[1]);
    }
    for (chosen_habit_id, flags) in &world.chosen_and_ran {
        assert_eq!(chosen_habit_id.as_ref(), Some(flags));
    }
}

#[then(expr = "each habit ran from some seed")]
fn each_habit_ran_from_some_seed(world: &mut World) {
    let mut flags: Vec<&String> = world.flags_by_seed.iter().flatten().collect();
    flags.sort();
    flags.dedup();
    assert_eq!(flags, ["polish", "sweep"]);
}

#[when(expr = "the GM queues {string} for Mira with Rowan present and a round runs")]
fn the_gm_queues_for_mira_with_rowan_present(world: &mut World, verb_ids: String) {
    let mut session = resume(world.pack());
    for verb_id in verb_ids.split(", ") {
        let intent = build_intent(&format!("gm-{verb_id}"), "mira", verb_id, None);
        session
            .queue_gm_intent(&build_rowan_presence(), intent, || {
                panic!("the GM chose the id")
            })
            .unwrap();
    }
    let output = run_round(&mut session, &build_rowan_presence());
    world.refusals = support::list_refusals(&output.reports);
}

#[then(expr = "the only refusal is {string}, and Mira ran no habit")]
fn the_only_refusal_is(world: &mut World, refusal: String) {
    assert_eq!(world.refusals, refusal);
    let flags = read_flags(&replay_world(world.pack()), "mira");
    assert_eq!(flags, Vec::<String>::new());
}

#[when(expr = "another round runs with Rowan present")]
fn another_round_runs(world: &mut World) {
    run_round(&mut resume(world.pack()), &build_rowan_presence());
}

#[then(expr = "Mira's wait lands and she leaves no door note")]
fn miras_wait_lands(world: &mut World) {
    assert_eq!(world.refusals, "");
    let ecs_world = replay_world(world.pack());
    assert_eq!(read_act(&ecs_world, "mira").last_act_round, 1);
    let notes = ecs_world
        .reader()
        .get::<component::Note>(&entity::Id::World);
    assert!(!notes.contains("note_mira_door"));
}

#[when(expr = "the idle rounds due after two hours run")]
fn the_idle_rounds_run(world: &mut World) {
    let mut session = resume(world.pack());
    let last_round_at = &session.world().last_round_at;
    let last_round_unix_secs = chrono::DateTime::parse_from_rfc3339(last_round_at)
        .unwrap_or_else(|err| panic!("{last_round_at}: {err}"))
        .timestamp();
    let now_unix_secs = u64::try_from(last_round_unix_secs).unwrap() + 2 * 3600;
    let outputs = session
        .commit_due_idle_rounds(now_unix_secs)
        .unwrap_or_else(|err| panic!("idle rounds: {err}"));
    assert!(outputs.len() > 1, "{} idle rounds", outputs.len());
    world.npc_decisions = list_npc_decisions(&outputs);
}

#[then(expr = "the idle rounds tell of no NPC decision")]
fn the_idle_rounds_tell_of_none(world: &mut World) {
    assert_eq!(world.npc_decisions, Vec::<String>::new());
}
