use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use spookery_engine::{self as engine, component, entity};

use crate::{build_rowan_presence, resolve_id, World};
use spookery_engine::round::Output;
use spookery_engine::testing::{self as support, read_act, read_position_text};

#[given(
    expr = "a docks rule overreach that costs {int} rest, adds {int} lamp oil and then removes {int}"
)]
fn a_docks_rule_overreach(world: &mut World, rest: i64, add: i64, remove: i64) {
    let pack = support::copy_pack("docks", "rollback");
    support::append(
        &pack.join("rules/verbs.yaml"),
        &format!(
            "
  - id: overreach
    when:
      verb: overreach
    cost: {{ meters: {{ rest: {rest} }} }}
    do:
      - item:
          of: place:docks_shop
          id: lamp_oil
          add: {add}
      - item:
          of: place:docks_shop
          id: lamp_oil
          add: -{remove}
"
        ),
    );
    support::match_save_to_pack(&pack);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[given(expr = "a docks rule spilled that rolls exert and then removes {int} lamp oil")]
fn a_docks_rule_spilled(world: &mut World, remove: i64) {
    let pack = support::copy_pack("docks", "spilled");
    support::append(
        &pack.join("rules/verbs.yaml"),
        &format!(
            "
  - id: spilled
    when:
      verb: spilled
    attempt:
      total: 2d6 + self.vigor
      success_at: 0
    do:
      - item:
          of: place:docks_shop
          id: lamp_oil
          add: -{remove}
"
        ),
    );
    support::match_save_to_pack(&pack);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[then(expr = "no roll is reported")]
fn no_roll_is_reported(world: &mut World) {
    assert_eq!(world.rowan_roll_count, 0, "a refused verb reported a roll");
}

#[given(
    expr = "a docks pack where Aldric's cast file holds a ten-tick verb \"ask\" that lowers the target's rest"
)]
fn a_docks_pack_where_aldric_holds_a_timed_verb(world: &mut World) {
    let pack = support::copy_pack("docks", "timed-target");
    let path = pack.join("cast/aldric.md");
    let text = fs::read_to_string(&path).unwrap();
    let rule = "  eligible: false
rules:
  - id: ask
    when: { verb: ask, target: actor }
    cost: { ticks: 10 }
    do: [meter: { of: target, id: rest, add: -1 }]
---";
    let next = text.replacen("  eligible: false\n---", rule, 1);
    assert_ne!(next, text, "aldric's front matter moved");
    fs::write(&path, next).unwrap();
    support::match_save_to_pack(&pack);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[when(expr = "Rowan asks Aldric and the session plays until the action ends")]
fn rowan_asks_aldric_until_it_ends(world: &mut World) {
    let pack = world.pack().to_path_buf();
    let lock = spookery_engine::lock::take(&pack).unwrap();
    let mut session =
        spookery_engine::startup::resume(&pack, lock).unwrap_or_else(|e| panic!("{e}"));
    session
        .queue_player_verb(
            &build_rowan_presence(),
            &"rowan".into(),
            "ask",
            Some("aldric"),
        )
        .unwrap_or_else(|refusal| panic!("ask aldric: {refusal:?}"));
    for round in 1..=6 {
        let output = session.play(&build_rowan_presence());
        output.unwrap_or_else(|err| panic!("round {round}: {err}"));
        let ecs_world = session.world();
        if !support::is_busy(ecs_world, "rowan") {
            break;
        }
        assert!(round < 6, "Rowan is still busy after {round} rounds");
    }
}

#[then(regex = r"^(?P<actor>\S+)'s rest is (?P<rest>\d+)$")]
fn rest_is(world: &mut World, actor: String, rest: i64) {
    let pack = world.pack();
    let (defs, now) = (support::load_defs(pack), support::replay_world(pack));
    let entity_id = spookery_engine::entity::Id::Actor(resolve_id(&defs, &actor).into());
    let rest_now = support::read_meter_value(&defs, &now, &entity_id, "rest");
    assert_eq!(rest_now, Ok(rest), "{:?}", world.round_error);
}

#[given(
    regex = r#"^a docks pack whose verbs hold a ten-tick verb "haul" that ends with a cost of 1 rest and (8 lamp oil|takes 8 lamp oil from the actor)$"#
)]
fn a_docks_pack_with_a_timed_haul(world: &mut World, refused_cost_or_effect: String) {
    let pack = support::copy_pack("docks", "timed-refused");
    let (item_cost, effect) = match refused_cost_or_effect.as_str() {
        "8 lamp oil" => (", items: { lamp_oil: 8 }", ""),
        _ => ("", "item: { of: self, id: lamp_oil, add: -8 }"),
    };
    support::append(
        &pack.join("rules/verbs.yaml"),
        &format!(
            "
  - id: haul
    when: {{ verb: haul }}
    cost: {{ ticks: 10 }}
    end: {{ cost: {{ meters: {{ rest: 1 }}{item_cost} }} }}
    do: [{effect}]
"
        ),
    );
    support::match_save_to_pack(&pack);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[when(expr = "Rowan hauls with no lamp oil and the session plays until the action ends")]
fn rowan_hauls_until_it_ends(world: &mut World) {
    let pack = world.pack().to_path_buf();
    let mut session = support::resume(&pack);
    session
        .queue_player_verb(&build_rowan_presence(), &"rowan".into(), "haul", None)
        .unwrap_or_else(|refusal| panic!("haul: {refusal:?}"));
    for round in 1..=6 {
        match session.play(&build_rowan_presence()) {
            Ok(output) => world.refusals.push_str(&list_refusals(&output.reports)),
            Err(err) => {
                world.round_error = Some(format!("round {round} failed: {err}"));
                return;
            }
        }
        let ecs_world = session.world();
        if !support::is_busy(ecs_world, "rowan") {
            break;
        }
    }
}

#[then(
    expr = "the ending round commits with Rowan's haul refused {word}, Rowan is no longer busy, and spook verify passes"
)]
fn the_refused_end_commits(world: &mut World, reason: String) {
    assert!(world.round_error.is_none(), "{:?}", world.round_error);
    assert_eq!(world.refusals, format!("rowan {reason}"));
    let pack = world.pack();
    let session = spookery_engine::peek(pack).unwrap_or_else(|err| panic!("open: {err}"));
    let ecs_world = session.world();
    assert!(!support::is_busy(ecs_world, "rowan"));
    spookery_engine::verification::journal::run(pack, None)
        .unwrap_or_else(|err| panic!("verify: {err}"));
}

#[given(expr = "a docks pack whose \"pick\" rule has a success_at that divides by zero")]
fn a_docks_pack_with_a_broken_pick(world: &mut World) {
    let pack = support::copy_pack("docks", "broken-success-at");
    support::append(
        &pack.join("rules/verbs.yaml"),
        "
  - id: pick
    when: { verb: pick }
    attempt: { total: 2d6 + self.vigor, success_at: \"10 / (self.vigor - 1)\" }
    do: []
",
    );
    support::match_save_to_pack(&pack);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[when(expr = "Rowan walks to the street and Wren plays pick in the same round")]
fn rowan_walks_and_wren_picks(world: &mut World) {
    let pick = build_intent("pick-1", "wren", "pick", None);
    let (_state, output) = walk_rowan(world.pack(), vec![pick]);
    world.refusals = list_refusals(&output.reports);
}

#[then(expr = "Wren's pick is refused {word} and Rowan is on the street")]
fn wrens_pick_is_refused(world: &mut World, reason: String) {
    assert_eq!(world.refusals, format!("wren {reason}"));
    let session = spookery_engine::peek(world.pack()).unwrap();
    assert_eq!(read_position_text(session.world(), "rowan"), "docks_street");
}

#[then(expr = "the next round plays and spook verify passes")]
fn the_next_round_plays_and_verify_passes(world: &mut World) {
    let pack = world.pack();
    let lock = spookery_engine::lock::take(pack).unwrap();
    let mut session =
        spookery_engine::startup::resume(pack, lock).unwrap_or_else(|err| panic!("open: {err}"));
    session
        .queue_gm_intent(
            &spookery_engine::Presence::default(),
            build_intent("wait-1", "wren", "wait", None),
            || panic!("the GM chose the id"),
        )
        .unwrap_or_else(|code| panic!("queue: {code}"));
    session
        .play(&spookery_engine::Presence::default())
        .unwrap_or_else(|err| panic!("play: {err}"));
    assert_eq!(session.world().round_index, 2);
    drop(session);
    spookery_engine::verification::journal::run(pack, None)
        .unwrap_or_else(|err| panic!("verify: {err}"));
}

#[given(
    expr = "a docks pack where the shop's \"rummage\" costs {int} rest and rolls against the actor's rest, and the shared \"rummage\" costs {int}"
)]
fn a_docks_pack_with_two_rummage_rules(world: &mut World, shop: i64, shared: i64) {
    let pack = support::copy_pack("docks", "rummage");
    let rule = format!(
        "  - id: rummage
    when: {{ verb: rummage }}
    cost: {{ meters: {{ rest: {shop} }} }}
    attempt: {{ total: 2d6 + self.vigor, success_at: self.rest }}
    do: []"
    );
    add_place_rules(&pack, "docks_shop", &rule);
    let rule = format!(
        "
  - id: rummage
    when: {{ verb: rummage }}
    cost: {{ meters: {{ rest: {shared} }} }}
    do: []
"
    );
    support::append(&pack.join("rules/verbs.yaml"), &rule);
    support::match_save_to_pack(&pack);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[given(expr = "the walk to the street costs {int} rest")]
fn the_walk_to_the_street_costs_rest(world: &mut World, rest: i64) {
    let path = world.pack().join("world/map.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let line = "  - path: docks_shop <-> docks_street\n";
    let cost = format!("    cost: {{ meters: {{ rest: {rest} }} }}\n");
    let split = format!(
        "  - path: docks_shop -> docks_street\n{cost}  - path: docks_street -> docks_shop\n"
    );
    let next = text.replacen(line, &split, 1);
    assert_ne!(next, text, "the shop has no two-way street path");
    fs::write(&path, next).unwrap();
    support::match_save_to_pack(world.pack());
}

#[when(expr = "Rowan walks to the street and rummages in the same round")]
fn rowan_walks_and_rummages(world: &mut World) {
    let rummage = build_intent("rummage", "rowan", "rummage", None);
    let (_state, output) = walk_rowan(world.pack(), vec![rummage]);
    world.rowan_success_ats = (output.reports.iter())
        .filter_map(|report| match report {
            engine::roll::Report::Rolled { actor_id, roll } if actor_id == "rowan" => {
                Some(roll.success_at)
            }
            _ => None,
        })
        .collect();
}

#[then(expr = "the GM sees Rowan's roll against success_at {int}")]
fn the_gm_sees_rowans_roll_against_success_at(world: &mut World, success_at: i64) {
    assert_eq!(world.rowan_success_ats, [success_at]);
}

#[given(expr = "a street rule that sets 2 flags and then takes 1 lamp oil when Rowan arrives")]
fn a_refused_street_rule(world: &mut World) {
    let pack = support::copy_pack("docks", "trigger-refused");
    let rule = "  - id: greeted
    when: { change: { arrive: here, subject: rowan } }
    do:
      - flag: { of: self, id: greeted, value: true }
      - flag: { of: self, id: welcomed, value: true }
      - item: { of: self, id: lamp_oil, add: -1 }";
    add_place_rules(&pack, "docks_street", rule);
    support::match_save_to_pack(&pack);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[when(expr = "Rowan walks to the street")]
fn rowan_walks_to_the_street(world: &mut World) {
    let (ecs_world, _output) = walk_rowan(world.pack(), Vec::new());
    let rowan = entity::Id::Actor("rowan".into());
    let flags = ecs_world.reader().get::<component::Flag>(&rowan);
    world.rowan_flag_count = flags.iter().count();
}

#[then(expr = "neither flag is set")]
fn neither_flag_is_set(world: &mut World) {
    assert_eq!(world.rowan_flag_count, 0, "flags were set");
}

#[given(expr = "the stair door stands open")]
fn the_stair_door_stands_open(world: &mut World) {
    support::edit_save(world.pack(), |now| {
        (now.get_mut::<component::Flag>(&entity::Id::Path("stairs".into())))
            .set("open", true)
            .unwrap();
    });
}

/// Twelve waits for `actor_ids` in turn, under ids `wait-1` to `wait-12`.
fn build_twelve_waits(actor_ids: &[&str]) -> Vec<spookery_protocol::QueueArgs> {
    (0..12)
        .map(|index| {
            let actor_id = actor_ids[index % actor_ids.len()];
            build_intent(&format!("wait-{}", index + 1), actor_id, "wait", None)
        })
        .collect()
}

#[when(expr = "Aldric queues 12 waits and then Mira travels through the {string} exit")]
fn twelve_waits_and_mira_travels(world: &mut World, exit: String) {
    let mut intents = build_twelve_waits(&["aldric"]);
    intents.push(build_intent("walk-mira", "mira", "travel", Some(&exit)));
    run_queued(world.pack(), &["rowan"], intents);
}

#[when(expr = "Harbormouse queues 12 waits and then Wren waits to Rowan while Rowan is present")]
fn twelve_harbormouse_waits_and_wren_waits_to_rowan(world: &mut World) {
    let mut intents = build_twelve_waits(&["harbormouse"]);
    intents.push(spookery_protocol::QueueArgs {
        message_to: Some(vec!["rowan".to_string()]),
        ..build_intent("wren-wait", "wren", "wait", None)
    });
    run_queued(world.pack(), &["rowan"], intents);
}

#[then(expr = "Wren's wait lands")]
fn wrens_wait_lands(world: &mut World) {
    let now = support::replay_world(world.pack());
    assert_eq!(read_act(&now, "wren").last_act_round, 1);
}

#[then(expr = "Mira has visited the Docks Shop")]
fn mira_has_visited_the_shop(world: &mut World) {
    let session = spookery_engine::peek(world.pack()).unwrap();
    let (ecs_world, mira) = (session.world(), entity::Id::Actor("mira".into()));
    assert_eq!(read_position_text(ecs_world, "mira"), "docks_shop");
    let visits = ecs_world.reader().get::<component::Visit>(&mira);
    let visited: Vec<&str> = visits.iter().map(|(place, _)| place).collect();
    assert!(visits.contains("docks_shop"), "{visited:?}");
}

#[when(
    expr = "the GM queues 12 waits for Harbormouse and Rowan and then Wren's wait, and the round plays"
)]
fn twelve_waits_and_then_wrens_wait(world: &mut World) {
    let mut intents = build_twelve_waits(&["harbormouse", "rowan"]);
    intents.push(build_intent("wren-wait", "wren", "wait", None));
    let (_state, output) = run_queued(world.pack(), &[], intents);
    world.refusals = list_refusals(&output.reports);
}

#[then(expr = "Wren's wait is refused BUDGET and nothing is left queued")]
fn wrens_wait_is_refused_budget(world: &mut World) {
    assert_eq!(world.refusals, "wren BUDGET");
    let session = spookery_engine::peek(world.pack()).unwrap();
    assert!(session.queued_intents().is_empty());
}

#[given(expr = "a docks rule \"stock_up\" that adds 1 lamp oil to the shop five times")]
fn a_docks_rule_stock_up(world: &mut World) {
    let pack = support::copy_pack("docks", "five-effects");
    let effect = "\n      - item: { of: place:docks_shop, id: lamp_oil, add: 1 }";
    let rule = format!(
        "\n  - id: stock_up\n    when: {{ verb: stock_up }}\n    do:{}\n",
        effect.repeat(5)
    );
    support::append(&pack.join("rules/verbs.yaml"), &rule);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[then(expr = "Rowan's verb is not refused")]
fn rowans_verb_is_not_refused(world: &mut World) {
    assert_eq!(world.refusals, "");
}

#[given(
    expr = "docks rules \"rearrange\", \"tidy\" and \"sweep\" that each set 10 flags on the world"
)]
fn docks_rules_that_each_set_ten_flags(world: &mut World) {
    let pack = support::copy_pack("docks", "busy-round");
    for verb_id in ["rearrange", "tidy", "sweep"] {
        let flags: String = (1..=10)
            .map(|index| {
                format!("\n      - flag: {{ of: world, id: {verb_id}_{index}, value: true }}")
            })
            .collect();
        let rule =
            format!("\n  - id: {verb_id}\n    when: {{ verb: {verb_id} }}\n    do:{flags}\n");
        support::append(&pack.join("rules/verbs.yaml"), &rule);
    }
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[when(
    expr = "Rowan plays rearrange, Wren plays tidy and Harbormouse plays sweep in the same round"
)]
fn three_players_play_in_one_round(world: &mut World) {
    let intents = vec![
        build_intent("rowan-rearrange", "rowan", "rearrange", None),
        build_intent("wren-tidy", "wren", "tidy", None),
        build_intent("harbormouse-sweep", "harbormouse", "sweep", None),
    ];
    let (ecs_world, output) = run_queued(world.pack(), &[], intents);
    world.refusals = list_refusals(&output.reports);
    let flags = ecs_world
        .reader()
        .get::<component::Flag>(&entity::Id::World);
    world.world_flag_count = flags.iter().count();
}

#[then(expr = "all {int} flags are set and no verb is refused")]
fn all_flags_are_set_and_no_verb_is_refused(world: &mut World, count: usize) {
    assert_eq!(world.refusals, "");
    assert_eq!(world.world_flag_count, count);
}

#[given(expr = "a docks rule \"recall\" that writes {int} memories")]
fn a_docks_rule_recall(world: &mut World, count: usize) {
    let pack = support::copy_pack("docks", "memories");
    let memories: String = (1..=count)
        .map(|index| format!("\n      - memory: {{ to: self, text: Line {index} was kept. }}"))
        .collect();
    let rule = format!("\n  - id: recall\n    when: {{ verb: recall }}\n    do:{memories}\n");
    support::append(&pack.join("rules/verbs.yaml"), &rule);
    make_mira_ineligible(&pack);
    world.pack = Some(pack);
}

#[when(expr = "Rowan recalls and then Wren recalls in the same round")]
fn rowan_recalls_and_wren_recalls(world: &mut World) {
    let intents = vec![
        build_intent("rowan-recall", "rowan", "recall", None),
        build_intent("wren-recall", "wren", "recall", None),
    ];
    let (_state, output) = run_queued(world.pack(), &[], intents);
    world.refusals = list_refusals(&output.reports);
}

#[then(expr = "neither recall is refused")]
fn neither_recall_is_refused(world: &mut World) {
    assert_eq!(world.refusals, "");
}

/// Rowan, present, takes the street exit, then `next_intents` play in the same round.
fn walk_rowan(
    pack: &Path,
    next_intents: Vec<spookery_protocol::QueueArgs>,
) -> (engine::ecs::World<engine::Save>, Output) {
    let mut intents = vec![build_intent(
        "walk",
        "rowan",
        "travel",
        Some("docks_shop.docks_street"),
    )];
    intents.extend(next_intents);
    let (ecs_world, output) = run_queued(pack, &["rowan"], intents);
    assert_eq!(read_position_text(&ecs_world, "rowan"), "docks_street");
    (ecs_world, output)
}

/// Give `place`, which has no rules, its own `rules:` list at the end of its frontmatter.
pub(crate) fn add_place_rules(pack: &Path, place: &str, rules: &str) {
    let path = pack.join(format!("world/places/{place}.md"));
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\nrules:"), "{place} has rules already");
    let next = text.replacen("\n---\n", &format!("\nrules:\n{rules}\n---\n"), 1);
    assert_ne!(next, text, "{place} has no closing fence");
    fs::write(&path, next).unwrap();
}

/// Each refused verb in `reports` as `actor CODE`, joined by commas.
pub(crate) fn list_refusals<'r>(
    reports: impl IntoIterator<Item = &'r engine::roll::Report>,
) -> String {
    let refused = reports.into_iter().filter_map(|report| match report {
        engine::roll::Report::Refused { actor_id, refusal } => {
            Some(format!("{actor_id} {}", refusal.code))
        }
        engine::roll::Report::Rolled { .. } => None,
    });
    refused.collect::<Vec<_>>().join(", ")
}

/// How many rolls `reports` holds for `actor_id`.
pub(crate) fn count_roll_reports(reports: &[engine::roll::Report], actor_id: &str) -> usize {
    let rolled = |report: &&engine::roll::Report| matches!(report, engine::roll::Report::Rolled { actor_id: roller_id, .. } if roller_id == actor_id);
    reports.iter().filter(rolled).count()
}

/// The lamp oil on the Docks Shop's shelf.
pub(crate) fn count_lamp_oil(ecs_world: &engine::ecs::World<engine::Save>) -> u32 {
    let shop = entity::Id::Place("docks_shop".into());
    let items = ecs_world.reader().get::<component::Item>(&shop);
    *items.get("lamp_oil").expect("lamp_oil missing")
}

/// The GM queues `intents`, then one round plays with a player present as each of
/// `present_actor_ids`.
pub(crate) fn run_queued(
    pack: &Path,
    present_actor_ids: &[&str],
    intents: Vec<spookery_protocol::QueueArgs>,
) -> (engine::ecs::World<engine::Save>, Output) {
    let lock = spookery_engine::lock::take(pack).unwrap();
    let mut session =
        spookery_engine::startup::resume(pack, lock).unwrap_or_else(|err| panic!("open: {err}"));
    let presence = spookery_engine::Presence {
        players: u32::try_from(present_actor_ids.len()).unwrap(),
        actors_present: present_actor_ids.iter().map(|id| (*id).into()).collect(),
    };
    for intent in intents {
        session
            .queue_gm_intent(&spookery_engine::Presence::default(), intent, || {
                panic!("the GM chose the id")
            })
            .unwrap_or_else(|code| panic!("queue: {code}"));
    }
    let output = session
        .play(&presence)
        .unwrap_or_else(|err| panic!("play: {err}"));
    (support::replay_world(pack), output)
}

/// The GM's `queue` command: `actor_id` plays `verb_id` at `target`, under `intent_id`.
pub(crate) fn build_intent(
    intent_id: &str,
    actor_id: &str,
    verb_id: &str,
    target: Option<&str>,
) -> spookery_protocol::QueueArgs {
    spookery_protocol::QueueArgs {
        id: Some(intent_id.to_string()),
        round_index: None,
        actor_id: Some(actor_id.to_string()),
        verb_id: Some(verb_id.to_string()),
        target: target.map(str::to_string),
        message_to: None,
        rationale_code: "test".to_string(),
    }
}

fn make_mira_ineligible(pack: &Path) {
    let path = pack.join("cast/mira.md");
    let text = fs::read_to_string(&path).unwrap();
    let next = text.replace("  eligible: true\n", "  eligible: false\n");
    assert_ne!(text, next, "mira was already ineligible");
    fs::write(&path, next).unwrap();
    support::match_save_to_pack(pack);
}

/// A cast member nell the save does not list, and a rule that marks her or reads her vigor
/// into Rowan.
#[given(
    regex = r#"^the docks pack has a cast member nell the save does not list and a rule "([^"]+)" that (marks her|reads her vigor)$"#
)]
fn a_cast_member_the_save_does_not_list(world: &mut World, rule_id: String, effect: String) {
    let pack = support::copy_pack("docks", "unlisted-actor");
    support::play_empty_round(&pack);
    fs::write(
        pack.join("cast/pc-nell.md"),
        "---\nschema: cast\nid: nell\ncontrol_type: pc\nplace: docks_shop\nname: Nell\nidle:\n  eligible: false\n---\nNell.\n",
    )
    .unwrap();
    let effect = match effect.as_str() {
        "marks her" => "flag: { of: nell, id: marked, value: true }",
        _ => "meter: { of: self, id: vigor, add: \"nell.vigor\" }",
    };
    support::append(
        &pack.join("rules/verbs.yaml"),
        &format!(
            "
  - id: {rule_id}
    when: {{ verb: {rule_id} }}
    do:
      - {effect}
"
        ),
    );
    spookery_engine::migrate_pack(&pack).unwrap_or_else(|err| panic!("migrate: {err}"));
    world.pack = Some(pack);
}

/// The GM queues Rowan's `verb`. The scenario keeps the round's refusals and Rowan's rolls.
#[when(expr = "Rowan plays {word}")]
fn rowan_plays(world: &mut World, verb: String) {
    let queued = build_intent(&format!("rowan-{verb}"), "rowan", &verb, None);
    let (_, output) = run_queued(world.pack(), &[], vec![queued]);
    world.refusals = list_refusals(&output.reports);
    world.rowan_roll_count = count_roll_reports(&output.reports, "rowan");
}

#[then(expr = "Rowan's verb is refused {word}")]
fn rowans_verb_is_refused(world: &mut World, reason: String) {
    assert_eq!(world.refusals, format!("rowan {reason}"));
}
