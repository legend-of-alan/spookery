//! A fresh docks copy shaped for one workload.

use std::fs;
use std::path::{Path, PathBuf};

use spookery_engine::testing;

use crate::workload::{Mode, Shape, Workload, DOCKS_ACTOR_COUNT};

/// The width and height the bench gives the shop's grid, and how many extra actors stand in one
/// row of it.
const SHOP_SIDE: usize = 64;

/// A docks copy with no habits but a `habits` workload's, the workload's extra actors, its commit
/// mode and its shape's rules, and a save matched to those files.
pub(crate) fn build(workload: &Workload) -> PathBuf {
    let pack_dir = testing::copy_pack("docks", "bench");
    testing::turn_off_habits(&pack_dir);
    let shop_path = pack_dir.join("world/areas/docks_shop.yaml");
    let text = fs::read_to_string(&shop_path).expect("the shop file reads");
    let wide_text = text.replace("size: [5, 4]", &format!("size: [{SHOP_SIDE}, {SHOP_SIDE}]"));
    assert_ne!(wide_text, text, "the shop's grid has another size");
    fs::write(&shop_path, wide_text).expect("the shop file writes");
    let (is_eligible, rules_yaml) = match workload.shape {
        Shape::Habits => (true, format!("rules:\n{SCORED_HABITS}")),
        _ => (false, String::new()),
    };
    for n in DOCKS_ACTOR_COUNT..workload.actors {
        let text = format!(
            "schema: cast\nid: extra_{n}\ncontrol_type: npc\narea: docks_shop\n\
             position: [{}, {}]\nname: Extra {n}\nidle:\n  eligible: {is_eligible}\nexamine_text: A dock hand.\n{rules_yaml}",
            n % SHOP_SIDE,
            2 + n / SHOP_SIDE
        );
        testing::add_actor(&pack_dir, &format!("extra_{n}"), &text);
    }
    if workload.shape == Shape::Habits {
        for actor_id in DOCKS_NPC_IDS {
            testing::replace_habits(&pack_dir, actor_id, SCORED_HABITS);
        }
    }
    if workload.mode == Mode::Pending {
        let past_last = workload.rounds + 1;
        let settings = format!("commit_every: {past_last}\ncheckpoint_every: {past_last}\n");
        testing::append(&pack_dir.join("pack.yaml"), &settings);
    }
    match workload.shape {
        Shape::Cascade => {
            let street_path = pack_dir.join("world/areas/docks_street.yaml");
            testing::append(&street_path, STREET_CASCADE);
            set_position(&pack_dir, "rowan", [2, 0], [3, 0]);
            set_position(&pack_dir, "wren", [2, 0], [3, 0]);
            set_position(&pack_dir, "bram", [4, 1], [2, 0]);
        }
        Shape::Refused => testing::append(&pack_dir.join("rules/verbs.yaml"), OVERREACH),
        Shape::Quiet | Shape::Habits | Shape::Simple | Shape::Rolls => {}
    }
    testing::match_save_to_pack(&pack_dir);
    pack_dir
}

/// Move `actor_id` from the tile `from` to the tile `to` in the save.
fn set_position(pack_dir: &Path, actor_id: &str, from: [i32; 2], to: [i32; 2]) {
    let save_path = pack_dir.join("state/save.yaml");
    let text = fs::read_to_string(&save_path).expect("the save reads");
    let render =
        |[x, y]: [i32; 2]| format!("  {actor_id}:\n    position:\n      - {x}\n      - {y}\n");
    let moved_text = text.replace(&render(from), &render(to));
    assert_ne!(moved_text, text, "{actor_id} stands somewhere else");
    fs::write(&save_path, moved_text).expect("the save writes");
}

/// The docks pack's NPCs.
const DOCKS_NPC_IDS: [&str; 4] = ["aldric", "bram", "briar", "mira"];

/// Three habits that all can run, two of them tied at the top while the actor has 1 vigor.
const SCORED_HABITS: &str = "  - id: sweep
    when: habit
    do: []
  - id: mend
    when: habit
    factors: [{ weight: self.vigor + 1 }, { weight: 1, if: { players: { op: '>=', value: 1 } } }]
    do: [flag: { of: self, id: mended, value: true }]
  - id: count
    when: habit
    factors: [{ weight: 3, if: { players: { op: '>=', value: 1 } } }]
    do: [flag: { of: self, id: counted, value: true }]
";

/// Costs 1 rest, adds 5 lamp oil to the shop's 4 and removes 10, which is refused
/// `OUT_OF_RANGE`, so the action rolls back.
const OVERREACH: &str = "
  - id: overreach
    when:
      verb: overreach
    cost: { meters: { rest: 1 } }
    do:
      - item: { of: area:docks_shop, tile: [2, 0], id: lamp_oil, add: 5 }
      - item: { of: area:docks_shop, tile: [2, 0], id: lamp_oil, add: -10 }
";

/// Bram arriving on the street sets its flag `a`, `a` sets `b` and `b` sets `c`. Bram leaving
/// clears all three, so the chain fires again on his next arrival.
const STREET_CASCADE: &str = "rules:
  - id: arrived
    when: { change: { arrive: here, subject: bram } }
    do:
      - flag: { of: area:docks_street, id: a, value: true }
  - id: chain_b
    when: { change: { flag: a, becomes: true } }
    do:
      - flag: { of: area:docks_street, id: b, value: true }
  - id: chain_c
    when: { change: { flag: b, becomes: true } }
    do:
      - flag: { of: area:docks_street, id: c, value: true }
  - id: left
    when: { change: { leave: here, subject: bram } }
    do:
      - flag: { of: area:docks_street, id: a, value: false }
      - flag: { of: area:docks_street, id: b, value: false }
      - flag: { of: area:docks_street, id: c, value: false }
";
