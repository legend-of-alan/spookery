use spookery_engine::testing::replay_world;
use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use serde_json::Value;
use spookery_engine::testing::roll;
use spookery_engine::{self as engine, component, ecs, entity, Save};

use super::host;
use super::rules::split_line;
use super::save::resolve_id;
use crate::support;
use crate::World;

/// Give `actor` one more of `item`.
fn give(now: &mut ecs::Writer<'_, Save>, actor: &str, item: &str) {
    let actor = entity::Id::Actor(actor.into());
    let mut items = now.get_mut::<component::Item>(&actor);
    items.shift(item, 1, None).unwrap();
}

fn read_hp(pack: &Path, actor_id: &str) -> i64 {
    let entity_id = spookery_engine::entity::Id::Actor(actor_id.into());
    let (defs, now) = (support::load_defs(pack), support::replay_world(pack));
    support::read_meter_value(&defs, &now, &entity_id, "hp").unwrap()
}

fn count(pack: &Path, actor: &str, item: &str) -> u32 {
    support::replay_world(pack)
        .reader()
        .get::<component::Item>(&entity::Id::Actor(actor.into()))
        .get(item)
        .copied()
        .unwrap_or(0)
}

fn read_wielded_item_id(pack: &Path, actor_id: &str) -> Option<String> {
    let (now, entity_id) = (
        support::replay_world(pack),
        entity::Id::Actor(actor_id.into()),
    );
    let wielded_item_id = now
        .reader()
        .get::<component::WieldedItemId>(&entity_id)
        .get();
    wielded_item_id.map(String::from)
}

/// One line with no GM: queue it, then commit its round.
fn handle_verb(
    pack: &Path,
    actor: &str,
    line: &str,
) -> Result<Vec<spookery_engine::round::Output>, spookery_engine::Refusal> {
    let mut session = super::save::open(pack);
    let actor = resolve_id(session.defs(), actor);
    let (verb, target) = split_line(line);
    let nobody = spookery_engine::Presence::default();
    session.queue_player_verb(&nobody, &actor.into(), verb, target)?;
    Ok(session
        .commit_then_fast_forward(
            &nobody,
            spookery_engine::testing::DOCKS_LAST_ROUND_UNIX_SECS,
        )
        .unwrap_or_else(|err| panic!("{line}: {err}")))
}

fn write_dagger(pack: &Path, rules: &str) {
    let path = pack.join("world/items/poisoned_dagger.md");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let section = if rules.is_empty() {
        "rules: []\n".to_string()
    } else {
        format!("rules:\n{rules}")
    };
    fs::write(
        path,
        format!(
            "---\nschema: item\nid: poisoned_dagger\nname: Poisoned dagger\ntags:\n  - weapon\n{section}---\n\nA dark blade.\n"
        ),
    )
    .unwrap();
}

const DAGGER_ATTACK: &str = "
  - id: attack
    when:
      verb: attack
      target: actor
    if:
      - wielding:
          subject: self
          id: poisoned_dagger
    attempt:
      total: 1d20 + self.might
      success_at: 0
    success:
      - meter:
          of: target
          id: hp
          add: -3
";

const DAGGER_STRIKE: &str = "
  - id: strike
    when:
      verb: strike
      target: actor
    do:
      - meter:
          of: target
          id: hp
          add: -4
";

const BARE_HANDS_ATTACK: &str = "
  - id: attack
    when:
      verb: attack
      target: actor
    attempt:
      total: 1d20 + self.might
      success_at: 0
    success:
      - meter:
          of: target
          id: hp
          add: -1
";

fn add_attack_rules(pack: &Path, attack: &str) {
    write_dagger(pack, attack);
    let mut verbs = fs::read_to_string(pack.join("rules/verbs.yaml")).unwrap();
    verbs.push_str(BARE_HANDS_ATTACK);
    fs::write(pack.join("rules/verbs.yaml"), verbs).unwrap();
}

fn hold_dagger(now: &mut ecs::Writer<'_, Save>, wield: bool) {
    now.get_mut::<component::Position>(&entity::Id::Actor("wren".into()))
        .set("gate_yard")
        .unwrap();
    give(now, "harbormouse", "poisoned_dagger");
    if wield {
        now.get_mut::<component::WieldedItemId>(&entity::Id::Actor("harbormouse".into()))
            .set(Some("poisoned_dagger"))
            .unwrap();
    }
}

#[given(expr = "harbormouse holds 1 tonic and has 3 of 10 hp")]
fn harbormouse_holds_a_tonic(world: &mut World) {
    let pack = support::copy_pack("docks", "tonic");
    let meters = pack.join("rules/meters.yaml");
    let text = fs::read_to_string(&meters).unwrap();
    let next = text.replace("base_cap: 12\n    max: 16", "base_cap: 10\n    max: 10");
    assert_ne!(text, next, "hp meter was not narrowed");
    fs::write(&meters, next).unwrap();
    let defs = support::load_defs(&pack);
    support::edit_save(&pack, |now| {
        support::edit_meter(&defs, now, "harbormouse", "hp", |hp| hp.base = 3);
    });
    world.pack = Some(pack);
}

#[when(regex = r#"^(?P<actor>[A-Z]\S*) types "(?P<text>.*)"$"#)]
fn actor_types(world: &mut World, actor: String, line: String) {
    let pack = world.pack.clone().unwrap();
    world.refusals = match handle_verb(&pack, &actor, &line) {
        Ok(outputs) => {
            let refused = list_refusals(outputs.iter().flat_map(|output| &output.reports));
            world.summary = outputs.into_iter().flat_map(|o| o.changed_keys).collect();
            refused
        }
        Err(err) => err.code.as_str().to_string(),
    };
}

/// Each verb `reports` told a player was refused, as `actor CODE`, joined by commas.
pub(crate) fn list_refusals<'r>(
    reports: impl IntoIterator<Item = &'r engine::roll::Report>,
) -> String {
    let refused = reports.into_iter().filter_map(|report| match report {
        engine::roll::Report::Refused {
            actor_id, refusal, ..
        } => Some(format!("{actor_id} {}", refusal.code.as_str())),
        engine::roll::Report::Rolled { .. } => None,
    });
    refused.collect::<Vec<_>>().join(", ")
}

#[then(expr = "harbormouse has 7 hp and 0 tonic")]
fn harbormouse_is_healed_and_empty(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    assert_eq!(read_hp(pack, "harbormouse"), 7);
    assert_eq!(count(pack, "harbormouse", "tonic"), 0);
}

#[then(expr = "{string} again is refused with {word} by the engine")]
fn again_is_refused(world: &mut World, line: String, code: String) {
    let pack = world.pack.as_ref().unwrap();
    let err = match handle_verb(pack, "harbormouse", &line) {
        Err(err) => err,
        Ok(_) => panic!("the second use was accepted"),
    };
    assert_eq!(err.code.as_str(), code);
    assert_eq!(read_hp(pack, "harbormouse"), 7);
    assert_eq!(count(pack, "harbormouse", "tonic"), 0);
    assert_eq!(
        support::replay_world(pack).round_index,
        1,
        "the refusal committed another round"
    );
}

#[given(expr = "docks_shop has 3 lamp_oil")]
fn docks_shop_has_3_lamp_oil(world: &mut World) {
    let pack = support::copy_pack("docks", "take");
    support::edit_save(&pack, |now| {
        let shop = entity::Id::Place("docks_shop".into());
        support::put_items(now, &shop, "lamp_oil", 3);
    });
    world.pack = Some(pack);
}

#[when(expr = "rowan takes lamp_oil")]
fn rowan_takes_oil(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    handle_verb(&pack, "rowan", "take lamp_oil")
        .unwrap_or_else(|err| panic!("{}", err.code.as_str()));
}

#[then(expr = "docks_shop has 2 and rowan has 1")]
fn the_oil_moved(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    let now = support::replay_world(pack);
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Place("docks_shop".into()))
            .get("lamp_oil")
            .copied(),
        Some(2)
    );
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Actor("rowan".into()))
            .get("lamp_oil")
            .copied()
            .unwrap_or(0),
        1
    );
}

#[given(expr = "harbormouse is claimed and holds 1 latch")]
async fn harbormouse_is_claimed_and_holds_a_latch(world: &mut World) {
    let pack = support::copy_pack("docks", "use-latch");
    support::edit_save(&pack, |now| give(now, "harbormouse", "latch"));
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    world.pack = Some(pack);
}

#[when(expr = "harbormouse plays {string}")]
async fn harbormouse_plays(world: &mut World, line: String) {
    let before = replay_world(world.pack.as_ref().unwrap());
    (world.world_time_before_ticks, world.round_index_before) =
        (before.world_time, before.round_index);
    let (_, text_since_offset) = host::send_player_line(world, &line, "\"kind\":\"refused\"").await;
    world.player_text_since_offset = text_since_offset;
}

#[then(expr = "harbormouse is refused with {word}")]
fn harbormouse_is_refused(world: &mut World, code: String) {
    let row = world
        .player_text_since_offset
        .lines()
        .find(|row| row.contains("\"kind\":\"refused\""))
        .unwrap_or_else(|| panic!("no refused message\n{}", world.player_text_since_offset));
    let message: Value = serde_json::from_str(row).unwrap();
    let payload = &message["payload"];
    assert_eq!(payload["code"], code.as_str(), "{payload}");
    assert!(payload.get("detail").is_none(), "{payload}");
}

#[then(expr = "no round was spent and harbormouse still holds 1 latch")]
fn no_round_was_spent(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    let now = replay_world(pack);
    assert_eq!(
        (now.world_time, now.round_index),
        (world.world_time_before_ticks, world.round_index_before),
        "a round was spent"
    );
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Actor("harbormouse".into()))
            .get("latch")
            .copied()
            .unwrap_or(0),
        1
    );
}

#[then(expr = "the line is refused with {word} and no round was written")]
fn the_line_is_refused_and_quiet(world: &mut World, code: String) {
    assert_eq!(world.refusals, code);
    let pack = world.pack.as_ref().unwrap();
    assert_eq!(support::replay_world(pack).round_index, 0);
}

#[when(expr = "rowan drops lamp_oil")]
fn rowan_drops_oil(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    let outputs = handle_verb(&pack, "rowan", "drop lamp_oil")
        .unwrap_or_else(|err| panic!("{}", err.code.as_str()));
    world.refusals = list_refusals(outputs.iter().flat_map(|output| &output.reports));
}

#[then(expr = "rowan is told MISSING_ITEM and still has no lamp_oil")]
fn the_drop_was_missing(world: &mut World) {
    assert_eq!(world.refusals, "rowan MISSING_ITEM");
    let pack = world.pack.as_ref().unwrap();
    let now = support::replay_world(pack);
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Actor("rowan".into()))
            .get("lamp_oil")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Place("docks_shop".into()))
            .get("lamp_oil")
            .copied(),
        Some(3)
    );
}

#[given(expr = "harbormouse holds a poisoned_dagger tagged weapon")]
fn harbormouse_holds_a_dagger(world: &mut World) {
    let pack = support::copy_pack("docks", "wield");
    write_dagger(&pack, "");
    support::edit_save(&pack, |now| give(now, "harbormouse", "poisoned_dagger"));
    world.pack = Some(pack);
}

#[then(expr = "harbormouse's wielded slot is poisoned_dagger")]
fn harbormouse_wielded_slot_is_poisoned_dagger(world: &mut World) {
    assert_eq!(
        read_wielded_item_id(world.pack.as_ref().unwrap(), "harbormouse").as_deref(),
        Some("poisoned_dagger")
    );
}

#[then(expr = "it is refused with NOT_A_WEAPON and the slot is unchanged")]
fn tonic_is_not_a_weapon(world: &mut World) {
    assert_eq!(world.refusals, "harbormouse NOT_A_WEAPON");
    assert_eq!(
        read_wielded_item_id(world.pack.as_ref().unwrap(), "harbormouse"),
        None
    );
}

#[given(expr = "harbormouse wields poisoned_dagger")]
fn harbormouse_wields_poisoned_dagger(world: &mut World) {
    let pack = support::copy_pack("docks", "armed");
    add_attack_rules(&pack, DAGGER_ATTACK);
    support::edit_save(&pack, |now| hold_dagger(now, true));
    world.pack = Some(pack);
}

#[given(expr = "harbormouse wields a poisoned_dagger with a strike rule")]
fn harbormouse_wields_a_poisoned_dagger_with_a_strike_rule(world: &mut World) {
    let pack = support::copy_pack("docks", "armed-strike");
    write_dagger(&pack, DAGGER_STRIKE);
    support::edit_save(&pack, |now| hold_dagger(now, true));
    world.pack = Some(pack);
}

#[given(expr = "harbormouse wields nothing")]
fn harbormouse_wields_nothing(world: &mut World) {
    let pack = support::copy_pack("docks", "bare");
    add_attack_rules(&pack, DAGGER_ATTACK);
    support::edit_save(&pack, |now| hold_dagger(now, false));
    world.pack = Some(pack);
}

#[when(expr = "harbormouse attacks wren")]
fn harbormouse_attacks_wren(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    handle_verb(&pack, "harbormouse", "attack wren")
        .unwrap_or_else(|err| panic!("{}", err.code.as_str()));
}

#[when(expr = "harbormouse drops poisoned_dagger")]
fn harbormouse_drops_poisoned_dagger(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    handle_verb(&pack, "harbormouse", "drop poisoned_dagger")
        .unwrap_or_else(|err| panic!("{}", err.code.as_str()));
}

#[then(expr = "harbormouse's wielded slot is empty in the same round")]
fn the_slot_clears_in_the_round(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    let now = support::replay_world(pack);
    assert_eq!(now.round_index, 1);
    assert_eq!(read_wielded_item_id(pack, "harbormouse"), None);
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Actor("harbormouse".into()))
            .get("poisoned_dagger")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Place("gate_yard".into()))
            .get("poisoned_dagger")
            .copied(),
        Some(1)
    );
}

#[given(expr = "wren saves against the poison with a seeded Constitution roll of 15 vs 12")]
fn wren_rolls_a_nested_attempt_on_a_seeded_roll(world: &mut World) {
    let pack = support::copy_pack("docks", "nested-attempt");
    let face = roll::read_faces(
        &roll::Key {
            seed: "docks-001".to_string(),
            round_index: 1,
            rule_id: "item:poisoned_dagger/attack".to_string(),
            subject_id: Some("harbormouse".into()),
            index: 1,
        },
        0,
        1,
        20,
    )
    .unwrap()[0];
    let stat = 15 - i64::from(face);
    let meters = fs::read_to_string(pack.join("rules/meters.yaml")).unwrap();
    fs::write(
        pack.join("rules/meters.yaml"),
        format!(
            "{meters}  - id: constitution\n    min: -20\n    base_cap: 20\n    max: 20\n    base: 0\n"
        ),
    )
    .unwrap();
    write_dagger(
        &pack,
        "
  - id: attack
    when:
      verb: attack
      target: actor
    if:
      - wielding:
          subject: self
          id: poisoned_dagger
    attempt:
      total: 1d20 + self.might
      success_at: 0
    success:
      - meter:
          of: target
          id: hp
          add: -3
      - attempt:
          by: target
          total: 1d20 + target.constitution
          success_at: 12
          success:
            - show:
                to: here
                text: The poison burns, then fades.
          miss:
            - meter:
                of: target
                id: hp
                add: -2
            - flag:
                of: target
                id: poisoned
                value: true
",
    );
    let mut verbs = fs::read_to_string(pack.join("rules/verbs.yaml")).unwrap();
    verbs.push_str(BARE_HANDS_ATTACK);
    fs::write(pack.join("rules/verbs.yaml"), verbs).unwrap();
    let defs = support::load_defs(&pack);
    support::edit_save(&pack, |now| {
        hold_dagger(now, true);
        support::edit_meter(&defs, now, "wren", "hp", |hp| hp.base = 10);
        let wren = entity::Id::Actor("wren".into());
        support::put_meter(now, &wren, "constitution", stat);
    });
    support::match_or_migrate_save(&pack);
    world.pack = Some(pack);
}

#[when(expr = "harbormouse hits a claimed wren with poisoned_dagger")]
async fn harbormouse_hits_a_claimed_wren_with_the_dagger(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    host::serve_in_process(world, &pack).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    host::claim_actor(world, &pack, "wren").await;
    world.wren_text_offset = host::find_player_client(world, "wren")
        .connection
        .text_offset();
    let _ = host::send_actor_line(
        world,
        "harbormouse",
        "attack wren",
        "\"kind\":\"attempt_outcome\"",
    )
    .await;
}

#[then(expr = "wren is told she saved")]
async fn wren_is_told_her_nested_attempt_succeeded(world: &mut World) {
    let needle = r#"{"kind":"attempt_outcome","outcome":"success"}"#;
    let added = host::wait_actor_from(world, "wren", world.wren_text_offset, needle).await;
    assert_eq!(
        added.matches(r#""kind":"attempt_outcome""#).count(),
        1,
        "{added}"
    );
}

#[then(expr = "wren loses 3 hp, is not poisoned and sees {string}")]
async fn the_poison_fades(world: &mut World, text: String) {
    let pack = world.pack.as_ref().unwrap();
    assert_eq!(read_hp(pack, "wren"), 7);
    assert!(!support::replay_world(pack)
        .reader()
        .get::<component::Flag>(&entity::Id::Actor("wren".into()))
        .contains("poisoned"));
    host::wait_actor_from(world, "wren", world.wren_text_offset, &text).await;
}

#[then(expr = "spook verify reproduces both rolls")]
fn verify_reproduces_both_rolls(world: &mut World) {
    let pack = world.pack.as_ref().unwrap();
    spookery_engine::verification::journal::run(pack, None).unwrap_or_else(|err| panic!("{err:?}"));
}
