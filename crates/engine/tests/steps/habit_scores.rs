//! Which of an NPC's scored habits a round runs, and how the GM's verbs and holds keep it from
//! them.

use cucumber::{given, then, when};

use spookery_engine::testing::{self as support, read_act, read_flags, replay_world, resume};
use spookery_engine::{component, entity, round, Presence, Session};

use super::rounds::{build_intent, build_presence};
use crate::{build_rowan_presence, World};

/// The rounds to wait for Mira's door note.
const ROUND_LIMIT: u64 = 10;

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

#[when(expr = "a round runs with Rowan beside Mira")]
fn a_round_runs_with_rowan_beside_mira(world: &mut World) {
    commit_round(&mut resume(world.pack()), &build_rowan_presence());
}

/// Of the NPCs, Aldric is in the shop with Rowan and Mira, and Briar is not. An empty `queue` queues
/// nothing.
#[when(expr = "the GM queues {string} for {word} with Rowan beside Mira and a round runs")]
fn the_gm_queues_for_npc(world: &mut World, queue: String, npc_id: String) {
    let mut session = resume(world.pack());
    queue_for(&mut session, &build_rowan_presence(), &npc_id, &queue);
    let output = commit_round(&mut session, &build_rowan_presence());
    world.is_engine_habits_only = output.is_engine_habits_only;
}

#[given(expr = "a change rule sets {string} on Mira when she sweeps")]
fn a_change_rule_sets_a_flag(world: &mut World, flag_id: String) {
    append_rule(
        world,
        "cast/mira.yaml",
        &format!(
            "  - id: note_the_sweep
    when: {{ change: {{ flag: sweep, becomes: true }} }}
    do: [flag: {{ of: self, id: {flag_id}, value: true }}]
"
        ),
    );
}

#[given(expr = "the verb {string} shows a text to all in its area")]
fn a_verb_shows_a_text(world: &mut World, verb_id: String) {
    append_rule(
        world,
        "rules/verbs.yaml",
        &format!(
            "  - id: {verb_id}
    when: {{ verb: {verb_id} }}
    do: [show: {{ to: here, text: A hail rings across the yard. }}]
"
        ),
    );
}

fn append_rule(world: &World, file: &str, rule_yaml: &str) {
    let path = world.pack().join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{}\n{rule_yaml}", text.trim_end())).unwrap();
    support::match_save_to_pack(world.pack());
}

#[given(expr = "Rowan's modifier ends in one tick")]
fn rowans_modifier_ends(world: &mut World) {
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
fn the_round_says_habits_did_all(world: &mut World, says: String) {
    assert_eq!(world.is_engine_habits_only, says == "says");
}

fn commit_round(session: &mut Session, presence: &Presence) -> round::Output {
    session
        .commit_round(presence)
        .unwrap_or_else(|err| panic!("round: {err}"))
}

/// `habit_ids` are the habits Mira ran, joined by `, `.
#[then(expr = "Mira ran {string}")]
fn mira_ran(world: &mut World, habit_ids: String) {
    let flags = read_flags(&replay_world(world.pack()), "mira");
    assert_eq!(flags.join(", "), habit_ids);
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
            commit_round(&mut resume(&copy), &build_rowan_presence());
            let flags = read_flags(&replay_world(&copy), "mira").join(" ");
            world.copies.push(copy);
            flags
        });
        world.flags_by_seed.push(flags_by_run.to_vec());
    }
}

#[then(expr = "both runs from a seed ran the same habit")]
fn both_runs_ran_the_same_habit(world: &mut World) {
    for flags_by_run in &world.flags_by_seed {
        assert_eq!(flags_by_run[0], flags_by_run[1]);
    }
}

#[then(expr = "each habit ran from some seed")]
fn each_habit_ran_from_some_seed(world: &mut World) {
    let mut flags: Vec<&String> = world.flags_by_seed.iter().flatten().collect();
    flags.sort();
    flags.dedup();
    assert_eq!(flags, ["polish", "sweep"]);
}

/// `queue` lists what the GM queues, joined by `, `: a verb, `hold` or `release`, or a verb and one
/// of them, as in `wait and hold`.
fn queue_for(session: &mut Session, presence: &Presence, actor_id: &str, queue: &str) {
    for (index, entry) in (queue.split(", ").filter(|entry| !entry.is_empty())).enumerate() {
        let (verb_id, hold_word) = match entry {
            "hold" | "release" => ("", entry),
            _ => entry.split_once(" and ").unwrap_or((entry, "")),
        };
        let hold = match hold_word {
            "" => None,
            "hold" => Some(true),
            "release" => Some(false),
            _ => panic!("{entry}"),
        };
        let intent = spookery_protocol::QueueArgs {
            verb_id: (!verb_id.is_empty()).then(|| verb_id.to_string()),
            hold,
            ..build_intent(&format!("gm-{index}"), actor_id, verb_id, None)
        };
        session
            .queue_gm_intent(presence, intent, || panic!("the GM chose the id"))
            .unwrap_or_else(|code| panic!("{entry}: {code}"));
    }
}

#[when(expr = "the GM queues {string} for Mira with Rowan present and a round runs")]
fn the_gm_queues_for_mira_with_rowan_present(world: &mut World, queue: String) {
    let mut session = resume(world.pack());
    queue_for(&mut session, &build_rowan_presence(), "mira", &queue);
    let output = commit_round(&mut session, &build_rowan_presence());
    world.refusals = support::list_refusals(&output.reports);
}

/// Reloads the session after the first round. The rounds are a heartbeat's, so an empty tick writes
/// nothing.
#[when(
    regex = r#"^the GM queues "([^"]*)" for Mira, then "([^"]*)" after (\d+) rounds, with a reload after the first, and rounds run with (Rowan present|nobody present) until she leaves her door note$"#
)]
fn rounds_run_until_the_door_note(
    world: &mut World,
    first: String,
    second: String,
    second_round_index: u64,
    players: String,
) {
    let presence = build_presence(&players);
    let pack = world.pack().to_path_buf();
    let mut session = resume(&pack);
    queue_for(&mut session, &presence, "mira", &first);
    for round_index in 1..=ROUND_LIMIT {
        let output = (session.run_round(&presence, 0)).unwrap_or_else(|err| panic!("round: {err}"));
        let reports = output.map(|output| output.reports).unwrap_or_default();
        world.refusals += &support::list_refusals(&reports);
        if round_index == 1 {
            world.has_mira_acted = read_act(session.world(), "mira").last_act_round == 1;
        }
        if has_door_note(&session) {
            world.door_note_round_index = Some(round_index);
            return;
        }
        if round_index == 1 {
            drop(session);
            session = resume(&pack);
        }
        if round_index == second_round_index {
            queue_for(&mut session, &presence, "mira", &second);
        }
    }
}

fn has_door_note(session: &Session) -> bool {
    let notes = (session.world().reader()).get::<component::Note>(&entity::Id::World);
    notes.contains("note_mira_door")
}

#[then(regex = "^Mira (left|did not leave) her door note$")]
fn mira_left_her_door_note(world: &mut World, left: String) {
    assert_eq!(has_door_note(&resume(world.pack())), left == "left");
}

#[then(regex = "^she (acted|did not act) in round 1$")]
fn she_acted_in_round_1(world: &mut World, acted: String) {
    assert_eq!(world.has_mira_acted, acted == "acted");
}

#[then(expr = "no verb was refused")]
fn no_verb_was_refused(world: &mut World) {
    assert_eq!(world.refusals, "");
}

#[then(expr = "she leaves the note in round {int}")]
fn she_leaves_the_note_in_round(world: &mut World, round_index: u64) {
    assert_eq!(world.door_note_round_index, Some(round_index));
}

#[then(expr = "the only refusal is {string}")]
fn the_only_refusal_is(world: &mut World, refusal: String) {
    assert_eq!(world.refusals, refusal);
}

#[when(expr = "{int} more rounds run with Rowan present")]
fn more_rounds_run(world: &mut World, count: usize) {
    for _ in 0..count {
        commit_round(&mut resume(world.pack()), &build_rowan_presence());
    }
}

#[given(expr = "those habits take {int} ticks, and Aldric has them too")]
fn those_habits_take_ticks(world: &mut World, ticks: u64) {
    let pack = world.pack();
    let cast_text = std::fs::read_to_string(pack.join("cast/mira.yaml")).unwrap();
    let (_, rules_yaml) = cast_text.split_once("rules:\n").unwrap();
    let timed_rules_yaml = rules_yaml.replace(
        "    do:",
        &format!("    cost: {{ ticks: {ticks} }}\n    do:"),
    );
    for actor_id in ["mira", "aldric"] {
        support::replace_habits(pack, actor_id, &timed_rules_yaml);
    }
}

#[then(expr = "Mira is free and Aldric is busy")]
fn mira_is_free_and_aldric_is_busy(world: &mut World) {
    let ecs_world = replay_world(world.pack());
    assert!(!support::is_busy(&ecs_world, "mira"));
    assert!(support::is_busy(&ecs_world, "aldric"));
}

#[when(expr = "the GM queues {string} for Mira and the idle rounds due after two hours run")]
fn the_idle_rounds_run(world: &mut World, queue: String) {
    let mut session = resume(world.pack());
    queue_for(&mut session, &Presence::default(), "mira", &queue);
    let last_round_at = &session.world().last_round_at;
    let last_round_unix_secs = chrono::DateTime::parse_from_rfc3339(last_round_at)
        .unwrap_or_else(|err| panic!("{last_round_at}: {err}"))
        .timestamp();
    let now_unix_secs = u64::try_from(last_round_unix_secs).unwrap() + 2 * 3600;
    let outputs = session
        .commit_due_idle_rounds(now_unix_secs)
        .unwrap_or_else(|err| panic!("idle rounds: {err}"));
    assert!(outputs.len() > 1, "{} idle rounds", outputs.len());
}
