use spookery_engine::testing::{is_busy, read_position_text, replay_world};
use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use spookery_engine::{component, ecs, entity, ActorId, Presence, Save};

use super::host;
use super::pack_copy::replace_in_file;
use super::process::{capture_play_stdout, play_as_pc, wait_play_until, write_play};
use crate::support::edit_save;
use crate::support::{self, copy_pack};
use crate::World;

/// The world time, in ticks, of an evening at the docks.
pub(crate) const EVENING_TICKS: u64 = 1290;

/// Rowan holds brass_key, and the stair door is open, as a round that ended with him in the
/// shop would have left it.
pub(crate) fn give_key_and_open_stairs(writer: &mut ecs::Writer<'_, Save>) {
    writer
        .get_mut::<component::Item>(&entity::Id::Actor("rowan".into()))
        .shift("brass_key", 1, None)
        .unwrap();
    (writer.get_mut::<component::Flag>(&entity::Id::Path("stairs".into())))
        .set("open", true)
        .unwrap();
}

/// Put `actor_id` on path `path_id`, walking it from `from_place_id` until tick `until_ticks`.
pub(crate) fn start_walk(
    defs: &spookery_engine::testing::PackDefs,
    writer: &mut ecs::Writer<'_, Save>,
    actor_id: &str,
    until_ticks: u64,
    from_place_id: &str,
    path_id: &str,
) {
    let path_def = defs.paths.get(&path_id.into());
    let exit = path_def.and_then(|path_def| path_def.get_exit_from(from_place_id));
    let exit = exit.unwrap_or_else(|| panic!("path {path_id} does not leave {from_place_id}"));
    let walk_action = spookery_engine::testing::PendingAction {
        verb_id: "travel".to_string(),
        source: spookery_engine::Source::Player,
        target: spookery_engine::Target::Path(path_id.into()),
        rule_id: "verb:travel".to_string(),
    };
    let actor_id = entity::Id::Actor(actor_id.into());
    writer
        .get_mut::<component::Position>(&actor_id)
        .set(exit.build_walker_position())
        .unwrap();
    writer
        .get_mut::<component::Act>(&actor_id)
        .set_busy(until_ticks, Some(walk_action))
        .unwrap();
}

fn add_toll(pack: &Path) {
    let path = pack.join("cast/bram.md");
    let text = fs::read_to_string(&path).unwrap();
    let next = text.replace(
        "  eligible: true\n",
        "  eligible: true\nrules:\n  - id: toll\n    when: habit\n    if:\n      - cycle:\n          id: day\n          from: 1260\n          to: 1320\n    do:\n      - flag:\n          of: self\n          id: tolled\n          value: true\n",
    );
    assert_ne!(text, next);
    fs::write(path, next).unwrap();
}

/// A trapdoor from the shop to a cellar, shown only to whoever carries `found_trapdoor`.
fn add_trapdoor(pack: &Path) {
    support::append(
        &pack.join("world/map.yaml"),
        "  - path: docks_shop -> cellar\n    id: trapdoor\n    revealed_by: found_trapdoor\n",
    );
    fs::write(
        pack.join("world/places/cellar.md"),
        "---\nschema: place\nid: cellar\nname: Cellar\n---\nUnder the shop.\n",
    )
    .unwrap();
}

#[given(expr = "the trapdoor is hidden and rowan does not carry found_trapdoor")]
async fn the_trapdoor_is_hidden(world: &mut World) {
    let pack = copy_pack("docks", "trapdoor");
    add_trapdoor(&pack);
    edit_save(&pack, |_| {});
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
    world.player_text_since_offset = host::read_player_text(world);
}

#[given(
    expr = "a docks session with a claimed PC and a second path to the street, alley, named back door"
)]
async fn a_second_path_to_the_street(world: &mut World) {
    let pack = copy_pack("docks", "alley");
    support::append(
        &pack.join("world/map.yaml"),
        "  - path: docks_shop -> docks_street\n    id: alley\n    name: back door\n",
    );
    edit_save(&pack, |_| {});
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "docks_street has no exit to mira_rooms")]
async fn docks_street_has_no_exit_to_mira_rooms(world: &mut World) {
    let pack = copy_pack("docks", "no-exit");
    edit_save(&pack, |now| {
        now.get_mut::<component::Position>(&entity::Id::Actor("rowan".into()))
            .set("docks_street")
            .unwrap();
    });
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[when(expr = "rowan goes to mira_rooms from docks_street")]
async fn rowan_goes_to_mira_rooms(world: &mut World) {
    let (offset, text_since_offset) =
        host::send_player_line(world, "travel mira_rooms", "NO_EXIT").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[when(expr = "rowan goes via the trapdoor")]
async fn rowan_goes_via_the_trapdoor(world: &mut World) {
    let (offset, text_since_offset) =
        host::send_player_line(world, "travel trapdoor", "NO_EXIT").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

/// Rowan's view lists the stairs and does not list the trapdoor.
#[then(expr = "rowan's view does not list the trapdoor")]
fn the_view_hides_the_trapdoor(world: &mut World) {
    let view = host::read_player_text(world);
    assert!(!view.contains("trapdoor"), "the view listed it\n{view}");
    assert!(view.contains("stairs"), "the view hid the stairs\n{view}");
}

#[then(expr = "the intent is refused with NO_EXIT and rowan stays in {word}")]
fn refused_no_exit_and_stays(world: &mut World, place: String) {
    assert!(
        world.player_text_since_offset.contains("NO_EXIT"),
        "{}",
        world.player_text_since_offset
    );
    let now = replay_world(host::find_pack(world));
    assert_eq!(read_position_text(&now, "rowan"), place);
    assert_eq!(now.world_time, 1080);
}

#[given(
    regex = r"^rowan stands in (docks_shop|mira_rooms), the stairs exit needs brass_key, rowan has none, and travel walks (at once|inside a nested attempt)$"
)]
async fn stairs_need_a_key(world: &mut World, place: String, walk: String) {
    let pack = copy_pack("docks", "locked");
    if place != "docks_shop" {
        edit_save(&pack, |now| {
            let rowan = &entity::Id::Actor("rowan".into());
            (now.get_mut::<component::Position>(rowan))
                .set(place.as_str())
                .unwrap();
        });
    }
    if walk == "inside a nested attempt" {
        super::pack_copy::replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "    do:\n      - move:\n          via: target\n",
            "    do:\n      - attempt:\n          total: 1\n          success_at: 1\n          success:\n            - move:\n                via: target\n",
        );
        support::match_save_to_pack(&pack);
    }
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[when(expr = "rowan goes via stairs")]
async fn rowan_goes_via_stairs(world: &mut World) {
    let before = replay_world(host::find_pack(world));
    (world.world_time_before_ticks, world.round_index_before) =
        (before.world_time, before.round_index);
    world.position_before = read_position_text(&before, "rowan");
    let (offset, text_since_offset) =
        host::send_player_line(world, "travel stairs", "\"kind\":").await;
    world.player_text_offset = offset;
    world.player_text_since_offset = text_since_offset;
}

#[then(expr = "rowan changed no state")]
fn rowan_changed_no_state(world: &mut World) {
    let now = replay_world(host::find_pack(world));
    assert_eq!(now.world_time, world.world_time_before_ticks);
    assert_eq!(now.round_index, world.round_index_before);
    assert_eq!(read_position_text(&now, "rowan"), world.position_before);
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Actor("rowan".into()))
            .get("brass_key")
            .copied()
            .unwrap_or(0),
        0
    );
}

#[when(
    expr = "the pack drops the stairs, and adds a cellar below the shop, its keeper and a story that rings at the street"
)]
fn the_pack_drops_the_stairs_and_adds_a_cellar(world: &mut World) {
    let pack = host::find_pack(world);
    let map_path = pack.join("world/map.yaml");
    let map = fs::read_to_string(&map_path).unwrap();
    let (head, rest) = map
        .split_once("  - path: docks_shop <-> mira_rooms\n")
        .unwrap();
    let (_, tail) = rest
        .split_once("    locked_text: The stair door is locked.\n")
        .unwrap();
    let cellar_path = "  - path: docks_shop <-> cellar\n    id: hatch\n";
    fs::write(&map_path, format!("{head}{cellar_path}{tail}")).unwrap();
    let cellar = "---\nschema: place\nid: cellar\nname: Cellar\n---\nA cellar.\n";
    fs::write(pack.join("world/places/cellar.md"), cellar).unwrap();
    let keeper = "---\nschema: cast\nid: cellarer\ncontrol_type: npc\nplace: cellar\nrules:\n  - id: dust_casks\n    when: habit\n    do: []\n---\nCounts casks.\n";
    fs::write(pack.join("cast/cellarer.md"), keeper).unwrap();
    let bell = "schema: story\nid: bell\nrules:\n  - id: ring\n    when: { change: { arrive: docks_street, subject: pc } }\n    do: [flag: { of: world, id: rang, value: true }]\n";
    fs::write(pack.join("story/bell.yaml"), bell).unwrap();
}

#[when(
    expr = "the pack adds a chute to the cellar that opens for anyone in the street, and shop verbs that slip into the cellar and leave a note in it"
)]
fn the_pack_adds_a_chute_and_shop_verbs(world: &mut World) {
    let pack = host::find_pack(world);
    let chute = "  - path: docks_street -> cellar\n    id: chute\n    if:\n      - flag:\n          of: world\n          id: passage\n          is: false\n    locked_text: The chute is shut.\n";
    let map_path = pack.join("world/map.yaml");
    let map = fs::read_to_string(&map_path).unwrap();
    fs::write(&map_path, format!("{map}{chute}")).unwrap();
    let slip = "  - id: slip\n    when:\n      verb: slip\n    do:\n      - move:\n          to: cellar\n          teleport: true\n";
    let scrawl = "  - id: scrawl\n    when:\n      verb: scrawl\n    do:\n      - note:\n          id: note_cellar\n          to:\n            - rowan\n          place: cellar\n          text: Down here.\n";
    let shop_path = pack.join("world/places/docks_shop.md");
    let shop = fs::read_to_string(&shop_path).unwrap();
    let shop = shop.replacen("\n---\n", &format!("\nrules:\n{slip}{scrawl}---\n"), 1);
    fs::write(&shop_path, shop).unwrap();
}

#[then(expr = "rowan is still in docks_shop and no note was left")]
fn rowan_is_still_in_the_shop_with_no_note(world: &mut World) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let now = session.world();
    assert_eq!(read_position_text(now, "rowan"), "docks_shop");
    let notes = now.reader().get::<component::Note>(&entity::Id::World);
    assert!(notes.get("note_cellar").is_none(), "the note was left");
}

#[then(expr = "none of what the pack added exists")]
fn none_of_what_the_pack_added_exists(world: &mut World) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    for text in [
        "cellarer",
        "place:cellar",
        "path:hatch",
        "path:chute",
        "story:bell",
    ] {
        let id = entity::Id::parse(text).unwrap();
        assert!(!session.world().reader().contains(&id), "{id} exists");
    }
}

#[then(expr = "rowan's only exit is docks_street")]
fn rowans_only_exit_is_docks_street(world: &mut World) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let view = session.perceive(&Presence::default(), "rowan").unwrap();
    let place_ids: Vec<_> = (view.place.exits.iter())
        .map(|exit| &exit.place_id)
        .collect();
    assert_eq!(place_ids, ["docks_street"]);
}

#[when(expr = "rowan tries the new path and then walks to the street")]
fn rowan_tries_the_new_path_and_walks(world: &mut World) {
    let mut session = super::save::open(host::find_pack(world));
    let (rowan, presence) = (
        "rowan".into(),
        Presence {
            players: 1,
            actors_present: vec!["rowan".into()],
        },
    );
    let refused = session.queue_player_verb(&presence, &rowan, "travel", Some("hatch"));
    world.refusals = refused
        .expect_err("the hatch is refused")
        .code
        .as_str()
        .to_string();
    let queued = session.queue_player_verb(&presence, &rowan, "travel", Some("docks_street"));
    queued.unwrap_or_else(|refusal| panic!("{refusal:?}"));
    session.play(&presence, "").unwrap();
}

#[then(
    expr = "the try is refused with {word}, rowan is in docks_street and the story has not rung"
)]
fn the_try_is_refused(world: &mut World, code: String) {
    assert_eq!(world.refusals, code);
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let now = session.world();
    assert_eq!(read_position_text(now, "rowan"), "docks_street");
    let flags = now.reader().get::<component::Flag>(&entity::Id::World);
    assert!(!flags.contains("rang"), "the story's rule fired");
}

#[then(
    expr = "the GM's status lists the loft and Mira, and not the cellar, its keeper or the keeper's habit"
)]
async fn the_gms_status_lists_only_what_exists(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    host::claim_gm(world).await;
    let status = host::send_gm_tool_call(world, 1, "status", "{}").await;
    for id in ["loft", "mira", "restock_lamp_oil"] {
        assert!(status.contains(id), "no {id}: {status}");
    }
    for id in ["cellar", "cellarer", "dust_casks"] {
        assert!(!status.contains(id), "{id}: {status}");
    }
}

#[given(expr = "a place rule with location to cellar, teleport true")]
async fn a_place_rule_teleports(world: &mut World) {
    let pack = copy_pack("docks", "teleport");
    add_trapdoor(&pack);
    let path = pack.join("world/places/docks_shop.md");
    let text = fs::read_to_string(&path).unwrap();
    let rules = "\nrules:\n  - id: slip\n    when:\n      verb: slip\n    do:\n      - move:\n          to: cellar\n          teleport: true\n";
    let text = text.replacen("\n---\n", &format!("{rules}---\n"), 1);
    assert!(text.contains("id: slip"), "{text}");
    fs::write(&path, text).unwrap();
    edit_save(&pack, |_| {});
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[then(expr = "the PC reaches cellar with no exit")]
async fn the_pc_reaches_the_cellar(world: &mut World) {
    let (_, text_since_offset) = host::send_player_line(world, "slip", "cellar").await;
    assert_eq!(
        read_position_text(&replay_world(host::find_pack(world)), "rowan"),
        "cellar",
        "{text_since_offset}"
    );
}

#[then(expr = "the world is at tick 1300 and rowan is in mira_rooms")]
fn rowan_is_in_mira_rooms_at_tick_1300(world: &mut World) {
    let now = replay_world(host::find_pack(world));
    assert_eq!(now.world_time, EVENING_TICKS + 10);
    assert_eq!(read_position_text(&now, "rowan"), "mira_rooms");
}

#[then(expr = "rowan's line shows {string}")]
async fn rowans_line_shows(world: &mut World, place_id: String) {
    let needle = format!("\"position\":{{\"place\":\"{place_id}\"");
    let added = host::wait_player_from(world, world.player_text_offset, &needle).await;
    assert!(added.contains(&needle), "{added}");
}

#[given(expr = "rounds are 5 ticks while a PC is claimed and the stairs exit costs 2 ticks")]
async fn claimed_rounds_are_five_ticks(world: &mut World) {
    let pack = copy_pack("docks", "exact-tick");
    edit_save(&pack, |now| {
        give_key_and_open_stairs(now);
        now.set_world_time(EVENING_TICKS);
    });
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[then(expr = "the round still ends at tick 1295")]
fn the_round_still_ends_at_tick_1295(world: &mut World) {
    assert_eq!(
        replay_world(host::find_pack(world)).world_time,
        EVENING_TICKS + 5
    );
}

#[then(expr = "a verb from rowan is accepted from the round starting at tick 1295")]
async fn the_next_round_accepts_a_verb(world: &mut World) {
    let (_, text_since_offset) = host::send_player_line(world, "wait", "\"kind\":").await;
    assert!(!text_since_offset.contains("BUSY"), "{text_since_offset}");
    let now = replay_world(host::find_pack(world));
    assert_eq!(now.world_time, EVENING_TICKS + 10);
    assert!(!is_busy(&now, "rowan"));
}

#[then(expr = "a round with a claimed PC advances world_time by 5 and an empty one by 60")]
fn rounds_never_shorten(_world: &mut World) {
    let one_pc_pack = copy_pack("docks", "one-pc-length");
    let mut one_pc_session = spookery_engine::testing::resume(&one_pc_pack);
    let one_human = spookery_engine::Presence {
        players: 1,
        actors_present: Vec::new(),
    };
    let wall = one_pc_session.world().last_round_at.clone();
    one_pc_session.play(&one_human, &wall).unwrap();
    drop(one_pc_session);
    let idle = copy_pack("docks", "idle-length");
    spookery_engine::testing::play_empty_round(&idle);
    let start = replay_world(&copy_pack("docks", "start-time")).world_time;
    assert_eq!(replay_world(&one_pc_pack).world_time - start, 5);
    assert_eq!(replay_world(&idle).world_time - start, 60);
}

#[given(expr = "rowan and nell are claimed and both busy, with no GM")]
async fn both_busy_without_a_gm(world: &mut World) {
    let pack = copy_pack("docks", "fast-forward");
    add_toll(&pack);
    let defs = support::load_defs(&pack);
    edit_save(&pack, |now| {
        now.set_world_time(EVENING_TICKS);
        start_walk(
            &defs,
            now,
            "rowan",
            EVENING_TICKS + 10,
            "docks_shop",
            "stairs",
        );
    });
    fs::write(
        pack.join("cast/pc-nell.md"),
        "---\nschema: cast\nid: nell\ncontrol_type: pc\nplace: docks_shop\nname: Nell\nidle:\n  eligible: false\n---\nNell.\n",
    )
    .unwrap();
    edit_save(&pack, |now| {
        start_walk(
            &defs,
            now,
            "nell",
            EVENING_TICKS + 5,
            "docks_shop",
            "docks_shop.docks_street",
        );
    });
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    host::claim_actor(world, &pack, "nell").await;
    world.pack = Some(pack);
}

#[then(
    expr = "the session plays rounds to tick 1295 then tick 1300 without waiting on the wall clock"
)]
async fn the_session_plays_rounds_through_both_arrivals(world: &mut World) {
    let (offset, _) = host::send_player_line(world, "wait", "BUSY").await;
    let rounds = host::wait_rounds_to_view(world, offset).await;
    assert_eq!(rounds, [EVENING_TICKS + 5, EVENING_TICKS + 10]);
    let now = replay_world(host::find_pack(world));
    assert_eq!(read_position_text(&now, "nell"), "docks_street");
    assert_eq!(read_position_text(&now, "rowan"), "mira_rooms");
}

#[given(expr = "a GM is in the session and both PCs are busy")]
async fn a_gm_and_two_busy_pcs(world: &mut World) {
    both_busy_without_a_gm(world).await;
    host::claim_gm(world).await;
}

#[then(expr = "nothing advances until the GM commits")]
async fn nothing_advances_until_commit(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let before = replay_world(&pack).world_time;
    let (_, text_since_offset) = host::send_player_line(world, "wait", "BUSY").await;
    assert!(text_since_offset.contains("BUSY"), "{text_since_offset}");
    assert_eq!(replay_world(&pack).world_time, before);
    let _ = host::send_gm_tool_call(world, 9, "commit", r#"{"include_round":true}"#).await;
    assert!(replay_world(&pack).world_time > before);
}

#[given(expr = "busy_until is 200 rounds away and max_fastforward_rounds is 12")]
async fn a_long_journey_and_the_cap(world: &mut World) {
    let pack = copy_pack("docks", "cap");
    let defs = support::load_defs(&pack);
    edit_save(&pack, |now| {
        now.set_world_time(EVENING_TICKS);
        start_walk(
            &defs,
            now,
            "rowan",
            EVENING_TICKS + 200 * 5,
            "docks_shop",
            "stairs",
        );
    });
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[then(expr = "12 rounds run and the rest continues on the next action")]
async fn twelve_rounds_then_more(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let (offset, text_since_offset) = host::send_player_line(world, "wait", "BUSY").await;
    assert!(text_since_offset.contains("BUSY"), "{text_since_offset}");
    assert_eq!(
        host::wait_rounds_to_view(world, offset).await.len(),
        12,
        "first burst"
    );
    let mid = replay_world(&pack).world_time;
    assert_eq!(mid, EVENING_TICKS + 12 * 5);
    assert!(is_busy(&replay_world(&pack), "rowan"));
    let (offset, text_since_offset) = host::send_player_line(world, "wait", "BUSY").await;
    assert!(text_since_offset.contains("BUSY"), "{text_since_offset}");
    assert_eq!(
        host::wait_rounds_to_view(world, offset).await.len(),
        12,
        "second burst"
    );
    assert_eq!(replay_world(&pack).world_time, mid + 12 * 5);
}

#[given(expr = "rowan visited the shop and mira_rooms in an earlier session")]
fn rowan_visited_both_rooms(world: &mut World) {
    let pack = copy_pack("docks", "map");
    add_trapdoor(&pack);
    edit_save(&pack, |now| {
        let rowan = entity::Id::Actor("rowan".into());
        let mut visits = now.get_mut::<component::Visit>(&rowan);
        let shop_path_ids = vec!["docks_street".into(), "stairs".into()];
        visits.set("docks_shop", shop_path_ids).unwrap();
        visits.set("mira_rooms", vec!["stairs".into()]).unwrap();
    });
    world.pack = Some(pack);
}

#[when(expr = "play joins the session again")]
async fn play_joins_again(world: &mut World) {
    play_as_pc(world, "rowan", &[]).await;
}

/// The map is the host's: each place rowan's save says they visited, with the exits
/// rowan saw there last.
#[then(expr = "play's map lists the shop and mira_rooms and not the trapdoor")]
async fn plays_map_lists_both_rooms(world: &mut World) {
    let offset = capture_play_stdout(world).len();
    write_play(world, "map");
    wait_play_until(
        world,
        |stdout| stdout[offset..].contains("Mira's Rooms\n  ") && stdout.ends_with('\n'),
        "the map",
    )
    .await;
    let after = &capture_play_stdout(world)[offset..];
    let map = &after[after.find("Docks Shop\n  ").unwrap_or_default()..];
    assert!(map.starts_with("Docks Shop\n  "), "{map}");
    assert!(map.contains("Mira's Rooms\n  "), "{map}");
    assert!(!map.contains("trapdoor"), "{map}");
}

#[when(expr = "rowan is claimed and goes to Docks Street")]
async fn rowan_is_claimed_and_goes_to_docks_street(world: &mut World) {
    let pack = world.pack.clone().unwrap();
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    let needle = "\"position\":{\"place\":\"docks_street\"";
    let (_, text_since_offset) = host::send_player_line(world, "travel docks_street", needle).await;
    world.player_text_since_offset = text_since_offset;
}

/// The street's exits go to the shop, which rowan visited, and to Gate Yard, which they did
/// not. The shop comes with the exits rowan saw there.
#[then(expr = "the Docks Street view carries the shop nearby, with its stairs, and not Gate Yard")]
fn the_docks_street_view_carries_the_shop_nearby_and_not_gate_yard(world: &mut World) {
    let view = (world.player_text_since_offset.lines())
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .map(|message| message["payload"].clone())
        .find(|payload| payload["kind"] == "view" && payload["position"]["place"] == "docks_street")
        .unwrap_or_else(|| panic!("no Docks Street view\n{}", world.player_text_since_offset));
    let nearby = view["nearby"].as_array().cloned().unwrap_or_default();
    let place_ids: Vec<&str> = (nearby.iter())
        .filter_map(|place| place["place"].as_str())
        .collect();
    assert_eq!(place_ids, ["docks_shop"], "{view}");
    let exit_names: Vec<&str> = (nearby[0]["exits"].as_array().unwrap().iter())
        .filter_map(|exit| exit["name"].as_str())
        .collect();
    assert!(exit_names.contains(&"stairs"), "{view}");
}

/// The way onto the lane: Briar steps aside, and the chock holds the cart's wheel.
const LANE_SCRIPT: &[&str] = &[
    "ask briar",
    "travel wheel_shed",
    "take chock",
    "travel gate_yard",
    "chock",
    "travel mill_lane",
];

#[when(expr = "the lane script is played with the stub GM")]
async fn the_lane_script_is_played_with_the_stub_gm(world: &mut World) {
    let pack = copy_pack("docks", "lane-script");
    host::listen(world, &pack).await;
    host::claim_gm(world).await;
    host::claim_actor(world, &pack, "harbormouse").await;
    world.pack = Some(pack.clone());
    let (lane, way) = LANE_SCRIPT.split_last().unwrap();
    for line in way {
        commit_line(world, line).await;
    }
    world.world_time_before_ticks = replay_world(&pack).world_time;
    commit_line(world, lane).await;
}

#[then(expr = "Harbormouse reaches the lane at the exit's cost in ticks and hears the ending")]
async fn harbormouse_reaches_the_lane_and_hears_the_ending(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let session = spookery_engine::peek(&pack).unwrap();
    let map = session.build_map(&ActorId::from("harbormouse")).unwrap();
    let lane = (map.iter().flat_map(|place| &place.exits))
        .find(|exit| exit.path_id == "gate_yard.mill_lane");
    let lane_ticks = lane.unwrap().ticks;
    assert!(lane_ticks > 0);
    let now = replay_world(&pack);
    assert_eq!(read_position_text(&now, "harbormouse"), "mill_lane");
    assert_eq!(now.world_time - world.world_time_before_ticks, lane_ticks);
    let flags = now.reader().get::<component::Flag>(&entity::Id::World);
    assert!(flags.contains("finished"), "finished is not set");
    host::wait_player_from(
        world,
        0,
        "The cart rolls out onto the lane. That is the end.",
    )
    .await;
}

/// The player sends `line`, then the GM commits its round.
async fn commit_line(world: &mut World, line: &str) {
    let offset = host::write_player_line(world, line);
    host::wait_player_from(world, offset, "\"kind\":\"queued\"").await;
    host::send_gm_tool_call(world, 2, "commit", r#"{"include_round":true}"#).await;
}

#[given(expr = "the two-way path between the shop and the street takes {int} ticks")]
fn the_shop_street_path_takes(world: &mut World, ticks: u64) {
    let pack = world.pack.clone().unwrap();
    replace_in_file(
        &pack.join("world/map.yaml"),
        "  - path: docks_shop <-> docks_street\n",
        &format!("  - path: docks_shop <-> docks_street\n    cost:\n      ticks: {ticks}\n"),
    );
    support::match_save_to_pack(&pack);
}

#[given(expr = "the stairs exit costs 10 ticks")]
async fn the_stairs_cost_ten_ticks(world: &mut World) {
    let pack = copy_pack("docks", "ten-ticks");
    replace_in_file(
        &pack.join("world/map.yaml"),
        "      ticks: 2\n",
        "      ticks: 10\n",
    );
    edit_save(&pack, |now| {
        give_key_and_open_stairs(now);
        now.set_world_time(EVENING_TICKS);
    });
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}
