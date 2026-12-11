//! Steps for `spook trace`: past rounds printed as text, one event on each line.

use std::collections::BTreeSet;

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use spookery_engine::testing::journal;
use spookery_engine::{component, entity};

use crate::support::edit_save;
use crate::World;

use super::host;

const EVENT_WORDS: [&str; 9] = [
    "round", "intent", "refusal", "effect", "dice", "step", "row", "entry", "note",
];

#[given(expr = "Rowan holds the brass key")]
fn rowan_holds_the_brass_key(world: &mut World) {
    edit_save(host::find_pack(world), |writer| {
        writer
            .get_mut::<component::Item>(&entity::Id::Actor("rowan".into()))
            .shift("brass_key", 1, None)
            .unwrap();
    });
}

#[when(expr = "the operator traces rounds {int} to {int}")]
async fn the_operator_traces_rounds(world: &mut World, from: u64, to: u64) {
    let pack = host::find_pack(world).to_path_buf();
    let (from, to) = (from.to_string(), to.to_string());
    host::run(world, &["trace", pack.to_str().unwrap(), &from, &to]).await;
}

#[when(expr = "the operator traces round {int}")]
async fn the_operator_traces_round(world: &mut World, round_index: u64) {
    let pack = host::find_pack(world).to_path_buf();
    let round_text = round_index.to_string();
    host::run(world, &["trace", pack.to_str().unwrap(), &round_text]).await;
}

/// Each journal line of the docks holds one round, so every line of a round carries its prefix.
#[then(expr = "every trace line starts with its round, its state_rev and an event word")]
fn every_trace_line_starts_with_its_prefix(world: &mut World) {
    assert!(!world.stdout.is_empty());
    let mut state_revs = std::collections::BTreeMap::new();
    for line in world.stdout.lines() {
        let (round_index, state_rev, event) = split_prefix(line);
        assert!(EVENT_WORDS.contains(&event), "{line}");
        let round_state_rev = *state_revs.entry(round_index).or_insert(state_rev);
        assert_eq!(state_rev, round_state_rev, "{line}");
    }
}

#[then(expr = "each round's round line gives the state_rev and time its journal line records")]
fn each_round_line_gives_its_recorded_time(world: &mut World) {
    let lines = journal::read_lines(host::find_pack(world)).unwrap();
    let recorded: Vec<String> = (lines.iter())
        .filter_map(|line| match line {
            journal::Line::Change(change) => Some(change),
            journal::Line::Checkpoint(_) => None,
        })
        .flat_map(|change| (change.state_rev_before + 1..).zip(&change.rounds))
        .map(|(state_rev, round)| {
            format!("r{}@{state_rev} {}", round.round_index, round.last_round_at)
        })
        .collect();
    let traced: Vec<String> = (world.stdout.lines())
        .filter(|line| split_prefix(line).2 == "round")
        .map(|line| {
            let (prefix, _) = line.split_once(' ').unwrap();
            format!("{prefix} {}", line.rsplit(' ').next().unwrap())
        })
        .collect();
    assert_eq!(traced, recorded);
}

#[then(expr = "the trace has these lines, each after its round's prefix")]
fn the_trace_has_these_lines(world: &mut World, step: &Step) {
    let table = step.table.as_ref().expect("a table of lines");
    for row in table.rows.iter().skip(1) {
        let round_index: u64 = row[0].parse().unwrap();
        let has_line = world.stdout.lines().any(|line| {
            let (_, rest) = line.split_once(' ').unwrap();
            split_prefix(line).0 == round_index && rest.starts_with(row[1].as_str())
        });
        assert!(
            has_line,
            "no line of round {round_index} starts {}\n{}",
            row[1], world.stdout
        );
    }
}

#[then(expr = "the trace holds rounds {int} to {int}")]
fn the_trace_holds_rounds(world: &mut World, first: u64, last: u64) {
    let traced: BTreeSet<u64> = world
        .stdout
        .lines()
        .map(|line| split_prefix(line).0)
        .collect();
    assert_eq!(traced, (first..=last).collect(), "{}", world.stdout);
}

/// The event words of round `round_index`'s lines, each once, in the order they first appear.
#[then(expr = "the event words of round {int} are {string}")]
fn the_event_words_of_round_are(world: &mut World, round_index: u64, words: String) {
    let mut traced: Vec<&str> = Vec::new();
    for line in world.stdout.lines() {
        let (line_round_index, _, event) = split_prefix(line);
        if line_round_index == round_index && !traced.contains(&event) {
            traced.push(event);
        }
    }
    assert_eq!(traced.join(" "), words, "{}", world.stdout);
}

/// The round, the `state_rev` and the event word a line of trace output starts with.
fn split_prefix(line: &str) -> (u64, u64, &str) {
    let (prefix, rest) = line.split_once(' ').unwrap_or_else(|| panic!("{line}"));
    let (round_text, state_rev_text) = (prefix.strip_prefix('r'))
        .and_then(|prefix| prefix.split_once('@'))
        .unwrap_or_else(|| panic!("{line}"));
    let event = rest.split(' ').next().unwrap();
    (
        round_text.parse().unwrap(),
        state_rev_text.parse().unwrap(),
        event,
    )
}
