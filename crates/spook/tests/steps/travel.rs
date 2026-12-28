use spookery_engine::testing::{add_actor, is_busy, read_area_id, replay_world};
use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use spookery_engine::{component, ecs, entity, Presence, Save};

use super::host;
use super::pack_copy::replace_in_file;
use super::process::{capture_play_stdout, play_as_pc, wait_play_until, write_play};
use crate::support::edit_save;
use crate::support::{self, copy_pack};
use crate::World;

/// The world time, in ticks, of an evening at the docks.
pub(crate) const EVENING_TICKS: u64 = 1290;

/// Put `actor_id` on tile `2,0` of `from_area_id`, its exits' tile, holding brass_key, with a travel
/// by `exit_id` under way that ends at tick `until_ticks`.
pub(crate) fn begin_timed_exit(
    writer: &mut ecs::Writer<'_, Save>,
    actor_id: &str,
    until_ticks: u64,
    from_area_id: &str,
    exit_id: &str,
) {
    support::give_item(writer, actor_id, "brass_key");
    support::set_area(writer, actor_id, from_area_id);
    support::set_position(writer, actor_id, [2, 0]);
    let travel_action = support::PendingAction {
        verb_id: "travel".to_string(),
        source: spookery_engine::Source::Player,
        target: spookery_engine::Target::Exit(exit_id.to_string()),
        area_id: from_area_id.into(),
        rule_id: "verb:travel".to_string(),
    };
    writer
        .get_mut::<component::Act>(&entity::Id::Actor(actor_id.into()))
        .set_busy(until_ticks, Some(travel_action))
        .unwrap();
}

fn add_toll(pack: &Path) {
    let path = pack.join("cast/bram.yaml");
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
    support::add_exit(
        pack,
        "docks_shop",
        "cellar",
        "    id: trapdoor\n    revealed_by: found_trapdoor\n",
    );
    fs::write(
        pack.join("world/areas/cellar.yaml"),
        "schema: area\nid: cellar\nname: Cellar\nmesh: placeholder.glb\ngrid:\n  size: [5, 4]\ndescription: Under the shop.\n",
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
    expr = "a docks session with a claimed PC and a second exit to the street, alley, named back door"
)]
async fn a_second_exit_to_the_street(world: &mut World) {
    let pack = copy_pack("docks", "alley");
    let fields = "    id: alley\n    name: back door\n";
    support::add_exit(&pack, "docks_shop", "docks_street", fields);
    edit_save(&pack, |_| {});
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[given(expr = "docks_street has no exit to mira_rooms")]
async fn docks_street_has_no_exit_to_mira_rooms(world: &mut World) {
    let pack = copy_pack("docks", "no-exit");
    edit_save(&pack, |now| {
        support::set_area(now, "rowan", "docks_street");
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
fn refused_no_exit_and_stays(world: &mut World, area_id: String) {
    assert!(
        world.player_text_since_offset.contains("NO_EXIT"),
        "{}",
        world.player_text_since_offset
    );
    let now = replay_world(host::find_pack(world));
    assert_eq!(read_area_id(&now, "rowan"), area_id);
    assert_eq!(now.world_time, 1080);
}

#[given(
    regex = r"^rowan stands in (docks_shop|mira_rooms), the stairs exit needs brass_key, rowan has none, and travel moves (at once|inside a nested attempt|after a teleport the attempt skips)$"
)]
async fn stairs_need_a_key(world: &mut World, area_id: String, timing: String) {
    let pack = copy_pack("docks", "locked");
    if area_id != "docks_shop" {
        edit_save(&pack, |now| {
            support::set_area(now, "rowan", &area_id);
        });
    }
    let attempt = match timing.as_str() {
        "inside a nested attempt" => "          success_at: 1\n          success:\n            - move:\n                via: target\n",
        "after a teleport the attempt skips" => "          success_at: 2\n          success:\n            - move:\n                to: loft\n                teleport: true\n          miss:\n            - move:\n                via: target\n",
        _ => "",
    };
    if !attempt.is_empty() {
        super::pack_copy::replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "    do:\n      - move:\n          via: target\n",
            &format!("    do:\n      - attempt:\n          total: 1\n{attempt}"),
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
    world.area_id_before = read_area_id(&before, "rowan");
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
    assert_eq!(read_area_id(&now, "rowan"), world.area_id_before);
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
    for (area_id, to_area_id) in [("docks_shop", "mira_rooms"), ("mira_rooms", "docks_shop")] {
        let stairs = format!("  - id: stairs\n    name: stairs\n    tile: [2, 0]\n    to_area: {to_area_id}\n    to_tile: [2, 0]\n    if:\n      - has_item:\n          subject: self\n          id: brass_key\n    locked_text: The stair door is locked.\n");
        let area_path = pack.join(format!("world/areas/{area_id}.yaml"));
        replace_in_file(&area_path, &stairs, "");
    }
    replace_in_file(&pack.join("world/areas/mira_rooms.yaml"), "exits:\n", "");
    support::add_exit(pack, "docks_shop", "cellar", "    id: hatch\n");
    let cellar =
        "schema: area\nid: cellar\nname: Cellar\nmesh: placeholder.glb\ngrid:\n  size: [5, 4]\ndescription: A cellar.\n";
    fs::write(pack.join("world/areas/cellar.yaml"), cellar).unwrap();
    let keeper = "schema: cast\nid: cellarer\ncontrol_type: npc\narea: cellar\nposition: [0, 0]\nrules:\n  - id: dust_casks\n    when: habit\n    do: []\nexamine_text: Counts casks.\n";
    add_actor(pack, "cellarer", keeper);
    let bell = "schema: story\nid: bell\nrules:\n  - id: ring\n    when: { change: { arrive: docks_street, subject: pc } }\n    do: [flag: { of: world, id: rang, value: true }]\n";
    fs::write(pack.join("story/bell.yaml"), bell).unwrap();
}

#[when(
    expr = "the pack adds a chute to the cellar that opens for anyone in the street, and shop verbs that slip into the cellar and leave a note in it"
)]
fn the_pack_adds_a_chute_and_shop_verbs(world: &mut World) {
    let pack = host::find_pack(world);
    let chute = "    id: chute\n    if:\n      - flag:\n          of: world\n          id: passage\n          is: false\n    locked_text: The chute is shut.\n";
    support::add_exit(pack, "docks_street", "cellar", chute);
    let slip = "  - id: slip\n    when:\n      verb: slip\n    do:\n      - move:\n          to: cellar\n          teleport: true\n";
    let scrawl = "  - id: scrawl\n    when:\n      verb: scrawl\n    do:\n      - note:\n          id: note_cellar\n          to:\n            - rowan\n          area: cellar\n          text: Down here.\n";
    let shop_path = pack.join("world/areas/docks_shop.yaml");
    support::append(&shop_path, &format!("rules:\n{slip}{scrawl}"));
}

#[then(expr = "rowan is still in docks_shop and no note was left")]
fn rowan_is_still_in_the_shop_with_no_note(world: &mut World) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let now = session.world();
    assert_eq!(read_area_id(now, "rowan"), "docks_shop");
    let notes = now.reader().get::<component::Note>(&entity::Id::World);
    assert!(notes.get("note_cellar").is_none(), "the note was left");
}

#[then(expr = "none of what the pack added exists")]
fn none_of_what_the_pack_added_exists(world: &mut World) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    for text in ["cellarer", "area:cellar", "story:bell"] {
        let id = entity::Id::parse(text).unwrap();
        assert!(!session.world().reader().contains(&id), "{id} exists");
    }
}

#[then(expr = "rowan's only exit is docks_street")]
fn rowans_only_exit_is_docks_street(world: &mut World) {
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let view = session.perceive(&Presence::default(), "rowan").unwrap();
    let area_ids: Vec<_> = (view.area.exits.iter()).map(|exit| &exit.area_id).collect();
    assert_eq!(area_ids, ["docks_street"]);
}

#[when(expr = "rowan tries the new exit and then goes to the street")]
fn rowan_tries_the_new_exit_and_the_street(world: &mut World) {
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
    session.commit_round(&presence).unwrap();
}

#[then(
    expr = "the try is refused with {word}, rowan is in docks_street and the story has not rung"
)]
fn the_try_is_refused(world: &mut World, code: String) {
    assert_eq!(world.refusals, code);
    let session = spookery_engine::peek(host::find_pack(world)).unwrap();
    let now = session.world();
    assert_eq!(read_area_id(now, "rowan"), "docks_street");
    let flags = now.reader().get::<component::Flag>(&entity::Id::World);
    assert!(!flags.contains("rang"), "the story's rule fired");
}

#[then(
    expr = "the GM's login lists the loft and Mira, and not the cellar, its keeper or the keeper's habit"
)]
async fn the_gms_login_lists_only_what_exists(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    host::claim_gm(world).await;
    let login = host::read_gm_text(world);
    let login = login.lines().next().unwrap_or_default();
    for id in ["loft", "mira", "restock_lamp_oil"] {
        assert!(login.contains(id), "no {id}: {login}");
    }
    for id in ["cellar", "cellarer", "dust_casks"] {
        assert!(!login.contains(id), "{id}: {login}");
    }
}

#[then(expr = "the world is at tick 1300 and rowan is in mira_rooms")]
fn rowan_is_in_mira_rooms_at_tick_1300(world: &mut World) {
    let now = replay_world(host::find_pack(world));
    assert_eq!(now.world_time, EVENING_TICKS + 10);
    assert_eq!(read_area_id(&now, "rowan"), "mira_rooms");
}

#[then(expr = "rowan's line shows {string}")]
async fn rowans_line_shows(world: &mut World, area_id: String) {
    let needle = format!("\"area\":{{\"area\":\"{area_id}\"");
    let added = host::wait_player_from(world, world.player_text_offset, &needle).await;
    assert!(added.contains(&needle), "{added}");
}

#[given(expr = "rounds are 5 ticks while a PC is claimed and a travel costs 2 ticks")]
async fn claimed_rounds_are_five_ticks(world: &mut World) {
    let pack = copy_pack("docks", "exact-tick");
    support::set_travel_cost(&pack, "{ ticks: 2 }");
    edit_save(&pack, |now| {
        support::give_item(now, "rowan", "brass_key");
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

#[given(expr = "rowan and nell are claimed and both busy, with no GM")]
async fn both_busy_without_a_gm(world: &mut World) {
    let pack = copy_pack("docks", "fast-forward");
    add_toll(&pack);
    edit_save(&pack, |now| {
        now.set_world_time(EVENING_TICKS);
        begin_timed_exit(now, "rowan", EVENING_TICKS + 10, "docks_shop", "stairs");
    });
    add_actor(
        &pack,
        "nell",
        "schema: cast\nid: nell\ncontrol_type: pc\narea: docks_shop\nposition: [0, 0]\nname: Nell\nidle:\n  eligible: false\nexamine_text: Nell.\n",
    );
    edit_save(&pack, |now| {
        begin_timed_exit(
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
    assert_eq!(read_area_id(&now, "nell"), "docks_street");
    assert_eq!(read_area_id(&now, "rowan"), "mira_rooms");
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
    let _ = host::send_gm_command(world, "commit", r#"{"include_round":true}"#).await;
    assert!(replay_world(&pack).world_time > before);
}

#[given(expr = "busy_until is 200 rounds away and max_fastforward_rounds is 12")]
async fn a_long_journey_and_the_cap(world: &mut World) {
    let pack = copy_pack("docks", "cap");
    edit_save(&pack, |now| {
        now.set_world_time(EVENING_TICKS);
        begin_timed_exit(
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
        let shop_exit_ids = vec!["docks_shop.docks_street".into(), "stairs".into()];
        visits.set("docks_shop", shop_exit_ids).unwrap();
        visits.set("mira_rooms", vec!["stairs".into()]).unwrap();
    });
    world.pack = Some(pack);
}

#[when(expr = "play joins the session again")]
async fn play_joins_again(world: &mut World) {
    play_as_pc(world, "rowan", &[]).await;
}

/// The map is the host's: each area rowan's save says they visited, with the exits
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
    let needle = "\"area\":{\"area\":\"docks_street\"";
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
        .find(|payload| {
            payload["kind"] == "actor_view" && payload["area"]["area"] == "docks_street"
        })
        .unwrap_or_else(|| panic!("no Docks Street view\n{}", world.player_text_since_offset));
    let nearby = view["nearby"].as_array().cloned().unwrap_or_default();
    let area_ids: Vec<&str> = (nearby.iter())
        .filter_map(|area| area["area"].as_str())
        .collect();
    assert_eq!(area_ids, ["docks_shop"], "{view}");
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
    world.round_index_before = replay_world(&pack).round_index;
    commit_line(world, lane).await;
}

#[then(expr = "Harbormouse reaches the lane in the round of the travel and hears the ending")]
async fn harbormouse_reaches_the_lane_and_hears_the_ending(world: &mut World) {
    let now = replay_world(host::find_pack(world));
    assert_eq!(read_area_id(&now, "harbormouse"), "mill_lane");
    assert_eq!(now.round_index, world.round_index_before + 1);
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
    host::send_gm_command(world, "commit", r#"{"include_round":true}"#).await;
}

#[given(expr = "a travel takes {int} ticks")]
fn a_travel_takes(world: &mut World, ticks: u64) {
    let pack = world.pack.as_ref().unwrap();
    support::set_travel_cost(pack, &format!("{{ ticks: {ticks} }}"));
    support::match_save_to_pack(pack);
}

#[given(expr = "a travel costs 10 ticks and rowan holds brass_key")]
async fn a_travel_costs_ten_ticks(world: &mut World) {
    let pack = copy_pack("docks", "ten-ticks");
    support::set_travel_cost(&pack, "{ ticks: 10 }");
    edit_save(&pack, |now| {
        support::give_item(now, "rowan", "brass_key");
        now.set_world_time(EVENING_TICKS);
    });
    host::listen(world, &pack).await;
    host::claim_rowan(world, &pack).await;
    world.pack = Some(pack);
}
