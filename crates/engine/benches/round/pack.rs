//! A fresh docks copy shaped for one workload.

use std::fs;
use std::path::PathBuf;

use spookery_engine::testing;

use crate::workload::{Mode, Shape, Workload, DOCKS_ACTOR_COUNT};

/// The docks NPCs whose idle habits the bench turns off.
const IDLE_NPCS: [&str; 3] = ["bram", "briar", "mira"];

/// A docks copy with no idle NPCs, the workload's extra actors, its commit mode and its shape's
/// rules, and a save matched to those files.
pub(crate) fn build(workload: &Workload) -> PathBuf {
    let pack_dir = testing::copy_pack("docks", "bench");
    for npc_id in IDLE_NPCS {
        let cast_path = pack_dir.join(format!("cast/{npc_id}.yaml"));
        let text = fs::read_to_string(&cast_path).expect("the cast file reads");
        let ineligible_text = text.replace("  eligible: true\n", "  eligible: false\n");
        assert_ne!(ineligible_text, text, "{npc_id} was already ineligible");
        fs::write(&cast_path, ineligible_text).expect("the cast file writes");
    }
    for n in DOCKS_ACTOR_COUNT..workload.actors {
        let text = format!(
            "schema: cast\nid: extra_{n}\ncontrol_type: npc\nplace: docks_shop\n\
             name: Extra {n}\nidle:\n  eligible: false\nexamine: A dock hand.\n"
        );
        fs::write(pack_dir.join(format!("cast/extra_{n}.yaml")), text)
            .expect("the cast file writes");
    }
    if workload.mode == Mode::Pending {
        let past_last = workload.rounds + 1;
        let settings = format!("commit_every: {past_last}\ncheckpoint_every: {past_last}\n");
        testing::append(&pack_dir.join("pack.yaml"), &settings);
    }
    match workload.shape {
        Shape::Cascade => {
            let street_path = pack_dir.join("world/places/docks_street.yaml");
            testing::append(&street_path, STREET_CASCADE);
        }
        Shape::Refused => testing::append(&pack_dir.join("rules/verbs.yaml"), OVERREACH),
        Shape::Quiet | Shape::Simple | Shape::Rolls => {}
    }
    testing::match_save_to_pack(&pack_dir);
    pack_dir
}

/// Costs 1 rest, adds 5 lamp oil to the shop's 4 and removes 10, which is refused
/// `OUT_OF_RANGE`, so the action rolls back.
const OVERREACH: &str = "
  - id: overreach
    when:
      verb: overreach
    cost: { meters: { rest: 1 } }
    do:
      - item: { of: place:docks_shop, id: lamp_oil, add: 5 }
      - item: { of: place:docks_shop, id: lamp_oil, add: -10 }
";

/// Bram arriving on the street sets its flag `a`, `a` sets `b` and `b` sets `c`. Bram leaving
/// clears all three, so the chain fires again on his next arrival.
const STREET_CASCADE: &str = "rules:
  - id: arrived
    when: { change: { arrive: here, subject: bram } }
    do:
      - flag: { of: place:docks_street, id: a, value: true }
  - id: chain_b
    when: { change: { flag: a, becomes: true } }
    do:
      - flag: { of: place:docks_street, id: b, value: true }
  - id: chain_c
    when: { change: { flag: b, becomes: true } }
    do:
      - flag: { of: place:docks_street, id: c, value: true }
  - id: left
    when: { change: { leave: here, subject: bram } }
    do:
      - flag: { of: place:docks_street, id: a, value: false }
      - flag: { of: place:docks_street, id: b, value: false }
      - flag: { of: place:docks_street, id: c, value: false }
";
