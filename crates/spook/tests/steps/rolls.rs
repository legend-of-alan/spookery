use spookery_engine::testing::replay_world;
use spookery_engine::{component, entity};
use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use serde_json::Value;

use crate::support::{self, copy_pack};
use crate::World;

use super::host::{self, wait};

/// Docks exert is 2d6 plus a vigor of 1, so the total is 3..=13.
const NOTICE_ROWS: &str = "
  - id: notice_sure
    when:
      verb: notice_sure
    attempt:
      total: 2d6 + self.vigor
      success_at: 3
    success:
      - flag:
          of: self
          id: braced
          value: true
    miss:
      - flag:
          of: self
          id: slipped
          value: true
  - id: notice_hard
    when:
      verb: notice_hard
    attempt:
      total: 2d6 + self.vigor
      success_at: 14
    success:
      - flag:
          of: self
          id: braced
          value: true
    miss:
      - flag:
          of: self
          id: slipped
          value: true
";

const CONTESTED_MARK_ROW: &str = "
  - id: mark
    when:
      verb: mark
      target: actor
    let:
      attack: 2d6 + self.vigor
      dodge: 2d6 + target.vigor
    attempt:
      total: attack
      success_at: dodge
      partial_at: dodge - 4
    success:
      - flag:
          of: target
          id: marked
          value: true
    partial:
      - flag:
          of: target
          id: grazed
          value: true
    miss:
      - flag:
          of: target
          id: missed
          value: true
";

const MIRA_VIGOR: i64 = 100;

#[when(expr = "the player rolls exert")]
async fn the_player_exerts(world: &mut World) {
    let (offset, text_since_offset) = host::send_player_line(world, "exert", "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[then(expr = "the player sees a roll success")]
async fn the_player_sees_a_success(world: &mut World) {
    world.player_text_since_offset = host::wait_player_from(
        world,
        world.player_text_offset,
        "{\"kind\":\"attempt_outcome\",\"outcome\":\"success\"}",
    )
    .await;
    assert!(
        !world.player_text_since_offset.contains("\"dice\""),
        "{}",
        world.player_text_since_offset
    );
    assert!(
        !world.player_text_since_offset.contains("\"success\":"),
        "{}",
        world.player_text_since_offset
    );
}

#[then(expr = "the GM sees the exert faces")]
async fn the_gm_sees_the_exert_faces(world: &mut World) {
    let text = host::wait_gm(world, "\"rolls\"").await;
    assert_dice_line_total(&read_committed(&text), "", 1, 0, "success");
}

#[then(expr = "the player sees a roll result without faces")]
async fn the_player_sees_an_outcome_without_faces(world: &mut World) {
    let added = host::wait_player_from(
        world,
        world.player_text_offset,
        "{\"kind\":\"attempt_outcome\",\"outcome\":",
    )
    .await;
    assert!(
        added.contains("{\"kind\":\"attempt_outcome\",\"outcome\":\"success\"}")
            || added.contains("{\"kind\":\"attempt_outcome\",\"outcome\":\"partial\"}")
            || added.contains("{\"kind\":\"attempt_outcome\",\"outcome\":\"miss\"}"),
        "{added}"
    );
    assert!(!added.contains("\"success\":"), "{added}");
    assert!(!added.contains("\"dice\""), "{added}");
}

#[given(expr = "a docks session where Mira can notice")]
async fn a_docks_session_where_mira_can_notice(world: &mut World) {
    let pack = copy_pack("docks", "npc-notice");
    world.pack = Some(pack.clone());
    super::pack_copy::add_verb(&pack, NOTICE_ROWS);
    support::match_save_to_pack(&pack);
    listen_and_claim_both(world, &pack).await;
    world.player_text_offset = host::read_player_text_offset(world);
}

#[given(expr = "a docks session where Mira's vigor contests a mark")]
async fn a_docks_session_where_miras_vigor_contests_a_mark(world: &mut World) {
    let pack = copy_pack("docks", "contested-mark");
    world.pack = Some(pack.clone());
    super::pack_copy::add_verb(&pack, CONTESTED_MARK_ROW);
    set_vigor(&pack, "mira", MIRA_VIGOR);
    crate::support::edit_save(&pack, |now| {
        now.get_mut::<component::Position>(&entity::Id::Actor("mira".into()))
            .set("docks_shop")
            .unwrap();
    });
    listen_and_claim_both(world, &pack).await;
}

#[when(expr = "the GM queues Mira's sure notice")]
async fn the_gm_queues_miras_sure_notice(world: &mut World) {
    queue_mira(world, "notice_sure").await;
}

#[when(expr = "the GM queues Mira's hard notice")]
async fn the_gm_queues_miras_hard_notice(world: &mut World) {
    queue_mira(world, "notice_hard").await;
}

#[when(expr = "an engine habit rolls an attempt for Mira")]
fn an_engine_habit_attempts_for_mira(world: &mut World) {
    let pack = copy_pack("docks", "npc-habit");
    world.pack = Some(pack.clone());
    insert_brace_habit(&pack);
    support::match_save_to_pack(&pack);
    spookery_engine::testing::commit_empty_round(&pack);
}

#[when(expr = "the player sends a line with a player prefix")]
async fn the_player_sends_a_line_with_a_player_prefix(world: &mut World) {
    let (offset, text_since_offset) =
        host::send_player_line(world, "player:nell exert", "\"kind\":\"refused\"").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[then(expr = "Mira is braced")]
fn mira_is_braced(world: &mut World) {
    assert_eq!(
        support::read_flags(&replay_world(host::find_pack(world)), "mira"),
        vec!["braced".to_string()]
    );
}

#[then(expr = "Mira slipped")]
fn mira_slipped(world: &mut World) {
    assert_eq!(
        support::read_flags(&replay_world(host::find_pack(world)), "mira"),
        vec!["slipped".to_string()]
    );
}

#[then(expr = "the mark missed Mira")]
fn the_mark_missed_mira(world: &mut World) {
    assert_eq!(
        support::read_flags(&replay_world(host::find_pack(world)), "mira"),
        vec!["missed".to_string()]
    );
}

#[then(expr = "the GM sees Mira's sure notice")]
async fn the_gm_sees_miras_sure_notice(world: &mut World) {
    assert_gm_dice_line_total(world, 1, 3, "success").await;
}

#[then(expr = "the GM sees Mira's failed notice")]
async fn the_gm_sees_miras_failed_notice(world: &mut World) {
    assert_gm_dice_line_total(world, 1, 14, "miss").await;
}

#[then(expr = "the player sees no attempt outcome message")]
async fn the_player_sees_no_attempt_outcome_message(world: &mut World) {
    let added =
        host::wait_player_from(world, world.player_text_offset, "\"kind\":\"actor_view\"").await;
    assert!(!added.contains("\"kind\":\"attempt_outcome\""), "{added}");
}

#[then(expr = "the player sees only their own roll")]
async fn the_player_sees_only_their_own_outcome(world: &mut World) {
    let added = host::wait_player_from(
        world,
        world.player_text_offset,
        "{\"kind\":\"attempt_outcome\",\"outcome\":\"miss\"}",
    )
    .await;
    assert_eq!(
        added.matches("\"kind\":\"attempt_outcome\"").count(),
        1,
        "{added}"
    );
    assert!(!added.contains("\"dice\""), "{added}");
    assert!(!added.contains("\"success\":"), "{added}");
}

#[then(expr = "the GM sees one roll read from the attack and dodge dice lines")]
fn the_gm_sees_attack_against_dodge(world: &mut World) {
    let payload = host::read_reply(&world.last_reply);
    let dice = payload["dice"]
        .as_array()
        .unwrap_or_else(|| panic!("{payload}"));
    assert_eq!(dice.len(), 2, "{payload}");
    let (faces, _) = dice[1]
        .as_str()
        .and_then(|line| line.strip_prefix("dodge: 2d6 → "))
        .and_then(|rest| rest.split_once(" = "))
        .unwrap_or_else(|| panic!("{payload}"));
    let face_sum = faces
        .split(", ")
        .map(str::parse::<i64>)
        .sum::<Result<i64, _>>()
        .unwrap_or_else(|err| panic!("{err}: {payload}"));
    assert_dice_line_total(&payload, "attack: ", 1, face_sum + MIRA_VIGOR, "miss");
}

#[then(expr = "play shows {int} successful rolls")]
async fn play_shows_successes(world: &mut World, successes: usize) {
    let succeeded = |stdout: &str| stdout.matches("Your roll succeeded.").count() >= successes;
    super::process::wait_play_until(world, succeeded, &format!("{successes} successful rolls"))
        .await;
}

#[then(expr = "{word}'s hp is {int}")]
async fn hp_is(world: &mut World, actor_id: String, expected: i64) {
    let pack = host::find_pack(world).to_path_buf();
    let entity_id = spookery_engine::entity::Id::Actor(actor_id.as_str().into());
    let defs = support::load_defs(&pack);
    wait::until(&format!("{actor_id} hp {expected}"), async || {
        let now = replay_world(&pack);
        match support::read_meter_value(&defs, &now, &entity_id, "hp") {
            Ok(hp) if hp == expected => Ok(()),
            got => Err(format!("hp {got:?}")),
        }
    })
    .await;
}

async fn listen_and_claim_both(world: &mut World, pack: &Path) {
    host::listen(world, pack).await;
    host::claim_gm(world).await;
    host::claim_rowan(world, pack).await;
}

async fn queue_mira(world: &mut World, verb_id: &str) {
    let args = format!(r#"{{"actor":"mira","verb":"{verb_id}"}}"#);
    let text = host::send_gm_tool_call(world, 4, "queue", &args).await;
    assert!(text.contains("\"id\""), "{text}");
    assert!(!text.contains("UNKNOWN_ID"), "{text}");
}

fn insert_brace_habit(pack: &Path) {
    let path = pack.join("cast/mira.md");
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read mira: {err}"));
    let next = text.replacen(
        "rules:\n  - id: leave_door_note\n",
        "rules:\n  - id: brace\n    when: habit\n    attempt:\n      total: 2d6 + self.vigor\n      success_at: 14\n    success:\n      - flag:\n          of: self\n          id: braced\n          value: true\n    miss:\n      - flag:\n          of: self\n          id: slipped\n          value: true\n  - id: leave_door_note\n",
        1,
    );
    assert_ne!(next, text, "mira habit was not inserted");
    fs::write(&path, next).unwrap_or_else(|err| panic!("write mira: {err}"));
}

/// Set `actor_id`'s vigor to `base`, through the writer.
fn set_vigor(pack: &Path, actor_id: &str, base: i64) {
    let defs = support::load_defs(pack);
    support::edit_save(pack, |now| {
        support::edit_meter(&defs, now, actor_id, "vigor", |vigor| vigor.base = base);
    });
}

async fn assert_gm_dice_line_total(world: &mut World, vigor: i64, success_at: i64, outcome: &str) {
    let text = host::wait_gm(world, "\"rolls\"").await;
    assert_dice_line_total(&read_committed(&text), "", vigor, success_at, outcome);
}

/// `payload` holds one 2d6 roll: its first dice line reads `<label>2d6 → a, b = a+b + vigor`, and
/// the roll totals that line against `success_at`.
fn assert_dice_line_total(
    payload: &Value,
    label: &str,
    vigor: i64,
    success_at: i64,
    outcome: &str,
) {
    let rolls = payload["rolls"]
        .as_array()
        .unwrap_or_else(|| panic!("{payload}"));
    assert_eq!(rolls.len(), 1, "{payload}");
    let line = payload["dice"][0]
        .as_str()
        .unwrap_or_else(|| panic!("{payload}"));
    assert!(
        line.starts_with(&format!("{label}2d6 → ")) && line.ends_with(&format!(" + {vigor}")),
        "{payload}"
    );
    assert_eq!(
        rolls[0]["total"].as_i64(),
        Some(read_dice_line_total(line)),
        "{payload}"
    );
    assert_eq!(
        rolls[0]["success_at"].as_i64(),
        Some(success_at),
        "{payload}"
    );
    assert_eq!(rolls[0]["outcome"].as_str(), Some(outcome), "{payload}");
    assert!(rolls[0].get("success").is_none(), "{payload}");
}

/// What a dice line comes to: `2d6 → 5, 2 = 7 + 1` is 8.
fn read_dice_line_total(line: &str) -> i64 {
    let (_, sum) = line.split_once(" = ").unwrap_or_else(|| panic!("{line}"));
    sum.split(" + ")
        .map(|part| part.parse::<i64>().unwrap_or_else(|_| panic!("{line}")))
        .sum()
}

/// The `committed` payload in a GM tool result: the first object whose `rolls` is not empty.
fn read_committed(text: &str) -> Value {
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if let Some(payload) = find_committed(&value) {
            return payload;
        }
    }
    panic!("tool result has no rolls\n{text}");
}

fn find_committed(value: &Value) -> Option<Value> {
    let rolls = value.get("rolls").and_then(Value::as_array);
    if rolls.is_some_and(|rolls| !rolls.is_empty()) {
        return Some(value.clone());
    }
    match value {
        Value::Object(map) => map.values().find_map(find_committed),
        Value::Array(items) => items.iter().find_map(find_committed),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

const PRESS_ROW: &str = "
  - id: press
    when:
      verb: press
      target: actor
    attempt:
      total: 1d1 + self.vigor
      success_at: 10
      partial_at: 7
    do:
      - flag:
          of: target
          id: touched
          value: true
    success:
      - flag:
          of: target
          id: clean
          value: true
    partial:
      - flag:
          of: target
          id: halfway
          value: true
    miss:
      - flag:
          of: target
          id: missed
          value: true
";

const NOTICE_PARTIAL_ROW: &str = "
  - id: notice_partial
    when:
      verb: notice_partial
    attempt:
      total: 1d1 + self.vigor
      success_at: 10
      partial_at: 7
    do:
      - flag:
          of: self
          id: touched
          value: true
    success:
      - flag:
          of: self
          id: clean
          value: true
    partial:
      - flag:
          of: self
          id: halfway
          value: true
    miss:
      - flag:
          of: self
          id: missed
          value: true
";

#[given(expr = "a docks session where press vigor base is {int}")]
async fn a_docks_session_where_press_vigor_base_is(world: &mut World, base: usize) {
    prepare_press(world, base as i64, true).await;
}

#[given(expr = "a docks copy where press vigor base is {int}")]
async fn a_docks_copy_where_press_vigor_base_is(world: &mut World, base: usize) {
    prepare_press(world, base as i64, false).await;
}

#[given(expr = "a docks session where Mira can partly notice")]
async fn a_docks_session_where_mira_can_partly_notice(world: &mut World) {
    let pack = copy_pack("docks", "press-notice");
    world.pack = Some(pack.clone());
    super::pack_copy::add_verb(&pack, NOTICE_PARTIAL_ROW);
    set_vigor(&pack, "mira", 6);
    support::match_save_to_pack(&pack);
    listen_and_claim_both(world, &pack).await;
    world.player_text_offset = host::read_player_text_offset(world);
}

#[when(expr = "the player presses Mira")]
async fn the_player_presses_mira(world: &mut World) {
    let (offset, text_since_offset) =
        host::send_player_line(world, "press mira", "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[when(expr = "the GM queues Mira's partial notice")]
async fn the_gm_queues_miras_partial_notice(world: &mut World) {
    queue_mira(world, "notice_partial").await;
}

#[then(expr = "Mira is touched and clean")]
fn mira_is_touched_and_clean(world: &mut World) {
    assert_eq!(
        support::read_flags(&replay_world(host::find_pack(world)), "mira"),
        vec!["clean".to_string(), "touched".to_string()]
    );
}

#[then(expr = "Mira is touched and halfway")]
fn mira_is_touched_and_halfway(world: &mut World) {
    assert_eq!(
        support::read_flags(&replay_world(host::find_pack(world)), "mira"),
        vec!["halfway".to_string(), "touched".to_string()]
    );
}

#[then(expr = "Mira is touched and missed")]
fn mira_is_touched_and_missed(world: &mut World) {
    assert_eq!(
        support::read_flags(&replay_world(host::find_pack(world)), "mira"),
        vec!["missed".to_string(), "touched".to_string()]
    );
}

#[then(expr = "the player sees outcome {string} and no faces")]
async fn the_player_sees_outcome_and_no_faces(world: &mut World, outcome: String) {
    let needle = format!("{{\"kind\":\"attempt_outcome\",\"outcome\":\"{outcome}\"}}");
    let added = host::wait_player_from(world, world.player_text_offset, &needle).await;
    world.player_text_since_offset = added;
    assert!(
        !world.player_text_since_offset.contains("\"dice\""),
        "{}",
        world.player_text_since_offset
    );
    assert!(
        !world.player_text_since_offset.contains("\"success\":"),
        "{}",
        world.player_text_since_offset
    );
    assert_eq!(
        world
            .player_text_since_offset
            .matches("\"kind\":\"attempt_outcome\"")
            .count(),
        1,
        "{}",
        world.player_text_since_offset
    );
}

#[then(expr = "the GM sees outcome {string} and the faces")]
async fn the_gm_sees_outcome_and_the_faces(world: &mut World, outcome: String) {
    let text = host::wait_gm(world, "\"rolls\"").await;
    assert_outcome_dice(&read_committed(&text), &outcome);
}

#[then(expr = "the roll outcome is not {string}")]
async fn the_player_does_not_see_outcome(world: &mut World, outcome: String) {
    let word = format!("\"outcome\":\"{outcome}\"");
    assert!(
        !world.player_text_since_offset.contains(&word),
        "{}",
        world.player_text_since_offset
    );
    let text = host::wait_gm(world, "\"rolls\"").await;
    assert!(!text.contains(&word), "{text}");
}

async fn prepare_press(world: &mut World, base: i64, is_claimed: bool) {
    let pack = copy_pack("docks", "press");
    world.pack = Some(pack.clone());
    super::pack_copy::add_verb(&pack, PRESS_ROW);
    set_vigor(&pack, "rowan", base);
    crate::support::edit_save(&pack, |now| {
        now.get_mut::<component::Position>(&entity::Id::Actor("mira".into()))
            .set("docks_shop")
            .unwrap();
    });
    if is_claimed {
        listen_and_claim_both(world, &pack).await;
    }
}

/// `payload` holds one roll with `outcome`, totalling its first dice line. A press rolls
/// `1d1 + self.vigor` against 10.
fn assert_outcome_dice(payload: &Value, outcome: &str) {
    let rolls = payload["rolls"]
        .as_array()
        .unwrap_or_else(|| panic!("{payload}"));
    assert_eq!(rolls.len(), 1, "{payload}");
    let roll = &rolls[0];
    assert_eq!(roll["outcome"].as_str(), Some(outcome), "{payload}");
    assert!(roll.get("success").is_none(), "{payload}");
    let line = payload["dice"][0]
        .as_str()
        .unwrap_or_else(|| panic!("{payload}"));
    assert_eq!(
        roll["total"].as_i64(),
        Some(read_dice_line_total(line)),
        "{payload}"
    );
    if line.starts_with("1d1 → ") {
        assert_eq!(roll["success_at"].as_i64(), Some(10), "{payload}");
    }
}

#[when(regex = r"^the player marks (?P<actor>\S+)$")]
async fn the_player_marks(world: &mut World, actor: String) {
    let defs = support::load_defs(host::find_pack(world));
    let line = format!("mark {}", support::resolve_id(&defs, &actor));
    let (offset, text_since_offset) = host::send_player_line(world, &line, "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}
