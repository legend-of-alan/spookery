//! The round crate has no cucumber harness. This is the scenario:
//!
//! ```gherkin
//! Feature: Triggers stop at the cap
//!
//!   Scenario: Random play stops trigger chains at the cap
//!     Given the docks pack
//!     And random change rules, including rules that set each other's watched values
//!     When random legal player verbs and habit rounds are played
//!     Then verification plays every round again
//!     And each round it plays shows at most max_trigger_depth trigger passes after each action
//!     And a round that hit the cap shows trigger_depth
//! ```
//!
//! The chain lives on rowan. It starts after each of that PC's actions that
//! leaves its lamp oil count higher than before the action, and runs to the cap
//! before the next action. Its first rule reads `assassination_debt`, a meter
//! only rowan carries, so a fire for another PC is refused. A journal line keeps only the hash
//! of what a round showed, so the rounds checked are the ones verification plays again, whose
//! hashes match the journal's.
//!
//! Deterministic in CI: 64 cases, seed `0x0018_0018`, no failure file.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::entity;
use crate::replay::save_file;
use crate::rules::effect;
use crate::store::records::{RoundRecord, Step};
use proptest::prelude::*;
use proptest::test_runner::{TestCaseError, TestRunner};

use super::support::{arb_rounds, build_runner_config, play_rounds, verify_every_round, TempPack};
use crate::testing::copy_pack;

#[derive(Clone, Debug)]
struct Chain {
    len: usize,
    extras: Vec<usize>,
}

/// `watch` is the flag that must become true. `None` watches lamp oil gained.
#[derive(Clone, Debug)]
struct RuleSpec {
    id: String,
    watch: Option<String>,
    effects: Vec<(String, bool)>,
}

#[test]
fn random_play_stops_trigger_chains_at_the_cap() {
    let mut runner = TestRunner::new(build_runner_config());
    let rounds = arb_rounds();
    let chain = pick_chain();
    let chains_started = AtomicUsize::new(0);
    runner
        .run(&(rounds, chain), |(rounds, chain)| {
            let pack = TempPack(copy_pack("docks", "prop-triggers"));
            let rules = install(&pack.0, &chain).map_err(TestCaseError::fail)?;
            play_rounds(&pack.0, &rounds).map_err(TestCaseError::fail)?;
            let started = assert_triggers_stop(&pack.0, &rules, rounds.len())?;
            chains_started.fetch_add(started, Ordering::Relaxed);
            Ok(())
        })
        .unwrap_or_else(|err| panic!("triggers property failed: {err}"));
    assert!(
        chains_started.into_inner() > 0,
        "no case started a trigger chain"
    );
}

fn pick_chain() -> impl Strategy<Value = Chain> {
    (2..=4usize).prop_flat_map(|len| {
        prop::collection::vec(0..len, 0..=2).prop_map(move |extras| Chain { len, extras })
    })
}

/// Check each round verification plays again against the chains `rules` start, and give back
/// how many chains started.
fn assert_triggers_stop(
    pack: &Path,
    rules: &[RuleSpec],
    rounds: usize,
) -> Result<usize, TestCaseError> {
    let max_trigger_depth = save_file::open(pack)
        .map_err(|err| TestCaseError::fail(err.to_string()))?
        .budget()
        .max_trigger_depth;
    let (mut flags, mut started) = (BTreeSet::new(), 0);
    for round in verify_every_round(pack, rounds)? {
        let starts = count_rowan_oil_gains(&round);
        flags = check_round(&round, rules, max_trigger_depth, flags, starts)?;
        started += starts;
    }
    Ok(started)
}

/// How many of the round's actions left rowan with more lamp oil, in order. A trigger pass
/// runs after each action and sees that action's net write.
fn count_rowan_oil_gains(record: &RoundRecord) -> usize {
    let mut nets: Vec<(&str, i64)> = Vec::new();
    for effect in &record.effects {
        let effect::Kind::Item {
            entity_id,
            id,
            delta,
            ..
        } = &effect.kind
        else {
            continue;
        };
        if *entity_id != entity::Id::Actor("rowan".into()) || id != "lamp_oil" {
            continue;
        }
        match nets
            .iter_mut()
            .find(|(intent, _)| *intent == effect.intent_id)
        {
            Some((_, net)) => *net += delta,
            None => nets.push((&effect.intent_id, *delta)),
        }
    }
    nets.iter().filter(|(_, net)| *net > 0).count()
}

fn check_round(
    record: &RoundRecord,
    rules: &[RuleSpec],
    max: u64,
    mut flags: BTreeSet<String>,
    starts: usize,
) -> Result<BTreeSet<String>, TestCaseError> {
    let logged: Vec<&str> = record
        .extra_steps
        .iter()
        .filter_map(|step| match step {
            Step::Rule(id) if id.starts_with("story:chain/") => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let mut index = 0usize;
    let mut capped = false;
    for _ in 0..starts {
        let (next_flags, hit) = check_chain(record, rules, max, flags, &logged, &mut index)?;
        flags = next_flags;
        capped |= hit;
    }
    if index != logged.len() {
        return Err(TestCaseError::fail(format!(
            "round {} logged trigger rules after the chains stopped: {}",
            record.round_index,
            logged.join(",")
        )));
    }
    let hit_cap = record.extra_steps.contains(&Step::TriggerDepth);
    if hit_cap != capped {
        return Err(TestCaseError::fail(format!(
            "round {} logged trigger_depth: {hit_cap}, a chain hit the cap {max}: {capped}
{:?}",
            record.round_index, record.extra_steps
        )));
    }
    Ok(flags)
}

/// One chain, from the oil gain that lights it, read off `logged` from `index`. Returns the
/// flags after it and whether it hit the cap.
fn check_chain(
    record: &RoundRecord,
    rules: &[RuleSpec],
    max: u64,
    mut flags: BTreeSet<String>,
    logged: &[&str],
    index: &mut usize,
) -> Result<(BTreeSet<String>, bool), TestCaseError> {
    let mut oil = true;
    let mut armed = BTreeSet::new();
    let mut passes = 0u64;
    loop {
        let ready = list_ready_rules(rules, oil, &armed);
        if ready.is_empty() {
            return Ok((flags, false));
        }
        if passes >= max {
            return Ok((flags, true));
        }
        oil = false;
        let mut next_flags = flags.clone();
        let mut next_armed = BTreeSet::new();
        for rule in ready {
            let Some(got) = logged.get(*index) else {
                return Err(TestCaseError::fail(format!(
                    "round {} stopped during pass {} before {}",
                    record.round_index,
                    passes + 1,
                    rule.id
                )));
            };
            if *got != rule.id {
                return Err(TestCaseError::fail(format!(
                    "round {} pass {} expected {} but logged {got}",
                    record.round_index,
                    passes + 1,
                    rule.id
                )));
            }
            *index += 1;
            apply_effects(&mut next_flags, &mut next_armed, &rule.effects);
        }
        flags = next_flags;
        armed = next_armed;
        passes += 1;
    }
}

fn list_ready_rules<'a>(
    rules: &'a [RuleSpec],
    oil: bool,
    armed: &BTreeSet<String>,
) -> Vec<&'a RuleSpec> {
    rules
        .iter()
        .filter(|rule| match &rule.watch {
            None => oil,
            Some(flag) => armed.contains(flag),
        })
        .collect()
}

fn apply_effects(
    flags: &mut BTreeSet<String>,
    armed: &mut BTreeSet<String>,
    effects: &[(String, bool)],
) {
    for (flag, value) in effects {
        if *value {
            if flags.insert(flag.clone()) {
                armed.insert(flag.clone());
            }
        } else if flags.remove(flag) {
            armed.remove(flag);
        }
    }
}

fn install(pack: &Path, chain: &Chain) -> Result<Vec<RuleSpec>, String> {
    let mut rules = Vec::new();
    let mut yaml = String::from("schema: story\nid: chain\nrules:\n");
    push_rule(
        &mut rules,
        &mut yaml,
        "light",
        None,
        vec![("c0".to_string(), true)],
    );
    for index in 0..chain.len {
        let local = format!("c{index}");
        let next = format!("c{}", (index + 1) % chain.len);
        push_rule(
            &mut rules,
            &mut yaml,
            &local,
            Some(local.clone()),
            vec![(next, true), (local.clone(), false)],
        );
    }
    for (index, watch) in chain.extras.iter().enumerate() {
        let local = format!("x{index}");
        let side = format!("s{index}");
        let watched = format!("c{watch}");
        push_rule(
            &mut rules,
            &mut yaml,
            &local,
            Some(watched),
            vec![(side, true)],
        );
    }
    let dir = pack.join("story");
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    fs::write(dir.join("chain.yaml"), yaml).map_err(|err| err.to_string())?;
    Ok(rules)
}

fn push_rule(
    rules: &mut Vec<RuleSpec>,
    yaml: &mut String,
    local: &str,
    watch: Option<String>,
    effects: Vec<(String, bool)>,
) {
    yaml.push_str(&build_rule_yaml(local, watch.as_deref(), &effects));
    rules.push(RuleSpec {
        id: format!("story:chain/{local}"),
        watch,
        effects,
    });
}

fn build_rule_yaml(id: &str, watch: Option<&str>, effects: &[(String, bool)]) -> String {
    let when = match watch {
        Some(flag_id) => format!("      change:\n        flag: {flag_id}\n        becomes: true\n"),
        None => "      change:\n        item: lamp_oil\n        gained: true\n    if:\n      - meter: { of: self, id: assassination_debt, op: \">=\", value: 0 }\n".to_string(),
    };
    let mut body = format!("  - id: {id}\n    when:\n{when}    do:\n");
    for (flag_id, value) in effects {
        let value = if *value { "true" } else { "false" };
        body.push_str(&format!(
            "      - flag:\n          of: self\n          id: {flag_id}\n          value: {value}\n"
        ));
    }
    body
}
