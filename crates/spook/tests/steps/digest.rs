use spookery_engine::testing::replay_world;
use std::fs;
use std::path::Path;

use cucumber::{given, then, when};
use spookery::protocol::ItemStack;
use spookery_engine::{component, entity, Note, Presence};

use crate::support::{self, run_spook};
use crate::World;

use super::host;

const METERS: &str = "\
meter rowan assassination_debt 2 6
meter place:docks_shop comfort 2 3
meter mira shop_day 1 1
";

/// `shop_day` sorts last, so its meter line ends every host printout.
const PRINTOUT_END: &str = "meter mira shop_day ";

const DOOR_NOTE: &str = "effect note 1 {\"id\":\"note_mira_door\",\"to\":[\"rowan\"],\"place\":\"docks_shop\",\"text\":\"Back at dusk. Oil on the shelf.\"}";

const HOST: &str = "\
effect note 1 {\"id\":\"note_mira_door\",\"to\":[\"rowan\"],\"place\":\"docks_shop\",\"text\":\"Back at dusk. Oil on the shelf.\"}
meter rowan assassination_debt 2 6
meter place:docks_shop comfort 2 3
meter mira shop_day 1 1
";

#[when(expr = "thirteen rounds pass")]
async fn thirteen_rounds_pass(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let arg = pack.to_str().unwrap();
    for round in 1..=13 {
        let (status, stdout, stderr) = run_spook(&["round", arg]).await;
        assert!(
            status.success(),
            "round {round}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
    }
    world.pack_files_before = host::read_files(&pack);
}

#[then(expr = "the host text lists the meters")]
fn the_host_text_lists_the_meters(world: &mut World) {
    assert_eq!(world.stdout, METERS);
}

#[then(expr = "the host text lists the door note")]
fn the_host_text_lists_the_door_note(world: &mut World) {
    assert_eq!(world.stdout, HOST);
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    assert_eq!(now.round_index, 13);
    assert_eq!(now.world_time, 1860);
    assert_eq!(now.last_round_at, "2026-01-01T00:00:00Z");
    assert_eq!(
        now.reader()
            .get::<component::Item>(&entity::Id::Place("docks_shop".into()))
            .get("lamp_oil")
            .copied(),
        Some(4u32)
    );
    let rowan = entity::Id::Actor("rowan".into());
    let debt = support::read_meter(&defs, &now, &rowan, "assassination_debt").unwrap();
    assert_eq!((debt.base, debt.offset), (2, 0));
}

#[given(expr = "a docks session with {string} claimed and no GM")]
async fn a_docks_session_with_one_pc_and_no_gm(world: &mut World, actor: String) {
    let pack = crate::support::copy_pack("docks", "host-round");
    host::listen(world, &pack).await;
    let printed = host::read_stdout(world).matches(PRINTOUT_END).count();
    host::claim_actor(world, &pack, &actor).await;
    host::wait_stdout(world, "the player's printout", |text| {
        text.matches(PRINTOUT_END).count() > printed
    })
    .await;
    world.pack = Some(pack);
}

#[given(expr = "a docks session with {word} set to {int} and {string} claimed")]
async fn a_docks_session_with_a_pack_key_and_one_pc(
    world: &mut World,
    key: String,
    rounds: u64,
    actor: String,
) {
    serve_with_one_pc(world, &key, rounds, "", &actor).await;
}

#[given(
    expr = "a docks session with {word} set to {int}, spook run given {string}, and {string} claimed"
)]
async fn a_docks_session_with_a_pack_key_run_flags_and_one_pc(
    world: &mut World,
    key: String,
    rounds: u64,
    flags: String,
    actor: String,
) {
    serve_with_one_pc(world, &key, rounds, &flags, &actor).await;
}

/// Serve a docks copy with `key` set to `rounds` from `spook run` given `flags`, and claim
/// `actor` once its printout arrives.
async fn serve_with_one_pc(world: &mut World, key: &str, rounds: u64, flags: &str, actor: &str) {
    let pack = crate::support::copy_pack("docks", "host-check");
    support::set_pack_rounds(&pack, key, rounds);
    let mut flag_args = vec!["--addr", "127.0.0.1:0"];
    flag_args.extend(flags.split_whitespace());
    host::run_with_flags(
        world,
        env!("CARGO_TARGET_TMPDIR").as_ref(),
        &pack,
        &flag_args,
    )
    .await;
    let printed = host::read_stdout(world).matches(PRINTOUT_END).count();
    host::claim_actor(world, &pack, actor).await;
    host::wait_stdout(world, "the player's printout", |text| {
        text.matches(PRINTOUT_END).count() > printed
    })
    .await;
    world.pack = Some(pack);
}

#[when(expr = "round 1's intents are taken out of its line")]
fn round_1s_intents_are_taken_out(world: &mut World) {
    let pack = host::find_pack(world);
    spookery_engine::testing::journal::rewrite_open_line(pack, "round-0001", |line| {
        let spookery_engine::testing::journal::Line::Change(change) = line else {
            panic!("round-0001 is not a change line");
        };
        assert!(
            !change.rounds[0].intents.is_empty(),
            "round 1 had no intent"
        );
        change.rounds[0].intents.clear();
    });
}

#[then(expr = "the host says verification failed at round {int}")]
async fn the_host_says_verification_failed(world: &mut World, round_index: u64) {
    let want = format!("verification failed: state_rev {round_index} round {round_index}: ");
    host::wait_stdout(world, &want, |text| text.contains(&want)).await;
}

#[then(expr = "the host has said once that verification failed at round {int}")]
fn the_host_has_said_once_that_verification_failed(world: &mut World, round_index: u64) {
    let want = format!("verification failed: state_rev {round_index} round {round_index}: ");
    let stdout = host::read_stdout(world);
    assert_eq!(stdout.matches(&want).count(), 1, "{stdout}");
}

#[then(expr = "spook run stops having said once that verification failed at round {int}")]
fn spook_run_stops_having_said_once(world: &mut World, round_index: u64) {
    let stdout = stop_and_read_stdout(world);
    let want = format!("verification failed: state_rev {round_index} round {round_index}: ");
    assert_eq!(stdout.matches(&want).count(), 1, "{stdout}");
}

#[then(expr = "spook run stops having said two different divergences at round {int}")]
fn spook_run_stops_having_said_two_different_divergences(world: &mut World, round_index: u64) {
    let stdout = stop_and_read_stdout(world);
    let want = format!("verification failed: state_rev {round_index} round {round_index}: ");
    let divergence_lines: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with(&want))
        .collect();
    assert_eq!(divergence_lines.len(), 2, "{stdout}");
    assert_ne!(divergence_lines[0], divergence_lines[1], "{stdout}");
}

/// Stop the live spook run, and read everything it printed on stdout.
fn stop_and_read_stdout(world: &mut World) -> String {
    let process = host::find_live_mut(world).process.as_mut();
    let process = process.unwrap_or_else(|| panic!("spook run is not running"));
    let (stdout, drains) = (process.stdout.clone(), std::mem::take(&mut process.drains));
    host::stop(world);
    for drain in drains {
        let _ = drain.join();
    }
    support::read_text(&stdout)
}

#[when(expr = "{string} waits {int} times, each round printed")]
async fn waits_each_round_printed(world: &mut World, actor: String, count: usize) {
    for _ in 0..count {
        has_waited_once(world, actor.clone()).await;
    }
}

#[when(expr = "spook run stops and starts again")]
async fn spook_run_stops_and_starts_again(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::stop(world);
    host::listen(world, &pack).await;
}

#[when(expr = "the operator runs status")]
async fn the_operator_runs_status(world: &mut World) {
    let pack = support::build_pack_arg(host::find_pack(world));
    host::run(world, &["status", &pack]).await;
}

#[when(expr = "the operator stops spook run")]
fn the_operator_stops_spook_run(world: &mut World) {
    host::stop(world);
}

#[given(expr = "{string} has waited once")]
#[when(expr = "{string} has waited once")]
#[then(expr = "{string} has waited once")]
async fn has_waited_once(world: &mut World, actor: String) {
    let printed = host::read_stdout(world).matches(PRINTOUT_END).count();
    host::send_actor_line(world, &actor, "wait", "\"kind\":").await;
    host::wait_stdout(world, "the wait's printout", |text| {
        text.matches(PRINTOUT_END).count() > printed
    })
    .await;
}

#[when(expr = "{string} waits three times")]
async fn waits_three_times(world: &mut World, actor: String) {
    for _ in 0..3 {
        host::send_actor_line(world, &actor, "wait", "\"kind\":").await;
    }
}

#[when(expr = "{string} releases its claim")]
async fn releases_its_claim(world: &mut World, actor: String) {
    let offset = host::read_stdout(world).len();
    world.host_text_offset = offset;
    host::release_actor(world, &actor).await;
    host::wait_stdout(world, "claim release", |text| {
        text.get(offset..)
            .is_some_and(|added| added.contains("meter "))
    })
    .await;
}

#[then(expr = "the status lists the door note")]
fn the_status_lists_the_door_note(world: &mut World) {
    assert!(world.stdout.contains(DOOR_NOTE), "{}", world.stdout);
}

#[then(expr = "the host printed the door note exactly once")]
fn the_host_printed_the_door_note_exactly_once(world: &mut World) {
    let text = host::read_stdout(world);
    assert_eq!(text.matches(DOOR_NOTE).count(), 1, "{text}");
}

#[then(expr = "every host printout ends with the meters")]
fn every_host_printout_ends_with_the_meters(world: &mut World) {
    let text = host::read_stdout(world);
    let body = text.split_once('\n').map(|(_, rest)| rest).unwrap_or("");
    let mut in_meters = false;
    let mut open = false;
    let mut saw = false;
    for line in body.lines().filter(|line| !line.is_empty()) {
        if line.starts_with("effect ") {
            assert!(
                !in_meters,
                "an effect followed a meter in one printout:\n{line}\n{body}"
            );
            open = true;
        } else if line.starts_with("meter ") {
            in_meters = true;
            open = true;
            if line.starts_with(PRINTOUT_END) {
                saw = true;
                in_meters = false;
                open = false;
            }
        } else {
            panic!("not an effect or a meter:\n{line}\n{body}");
        }
    }
    assert!(
        saw && !open,
        "a printout did not end with the meters\n{body}"
    );
}

#[then(expr = "the host's last printout lists the meters and no effect rows")]
fn the_hosts_last_printout_lists_the_meters(world: &mut World) {
    let text = host::read_stdout(world);
    let added = text.get(world.host_text_offset..).unwrap_or("");
    let lines: Vec<&str> = added.lines().filter(|line| !line.is_empty()).collect();
    assert!(
        !lines.is_empty() && lines.iter().all(|line| line.starts_with("meter ")),
        "{added}"
    );
}

#[given(expr = "the docks pack where Mira's door note is left to Wren in Mira's rooms")]
fn the_docks_pack_where_miras_door_note_is_left_to_wren(world: &mut World) {
    let pack = crate::support::copy_pack("docks", "hidden-note");
    rewrite_mira(
        &pack,
        "            - rowan\n          place: docks_shop\n",
        "            - wren\n          place: mira_rooms\n",
    );
    world.pack = Some(pack);
}

#[then(expr = "the player resume lists the door message")]
async fn the_player_resume_lists_the_door_message(world: &mut World) {
    let resume = read_player_resume(world, "rowan").await;
    assert_eq!(
        resume,
        serde_json::json!({
            "kind": "resume",
            "notes": [
                {
                    "id": "note_mira_door",
                    "to": ["rowan"],
                    "place": "docks_shop",
                    "text": "Back at dusk. Oil on the shelf."
                }
            ]
        })
        .to_string()
    );
    assert!(!resume.contains("effect location"));
    assert!(!resume.contains("lamp_oil"));
}

#[then(expr = "the player resume for {string} does not list {string}")]
async fn the_player_resume_for_does_not_list(world: &mut World, actor: String, note: String) {
    let pack = host::find_pack(world);
    let now = replay_world(pack);
    let notes = now.reader().get::<Note>(&entity::Id::World);
    assert!(notes.contains(&note), "the save has no {note}");
    let resume = read_player_resume(world, &actor).await;
    assert!(!resume.contains(&note), "resume listed {note}:\n{resume}");
}

#[then(expr = "the perceive view for {string} does not list {string}")]
fn the_perceive_view_for_does_not_list(world: &mut World, actor: String, note: String) {
    let pack = host::find_pack(world);
    let opened = spookery_engine::peek(pack).unwrap();
    let view = opened.perceive(&Presence::default(), &actor).unwrap();
    assert!(
        view.notes.iter().all(|message| message.id != note),
        "view listed {note}"
    );
}

/// The resume message the host sends when `actor` is claimed on a host running this pack.
async fn read_player_resume(world: &mut World, actor: &str) -> String {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    host::claim_actor(world, &pack, actor).await;
    let text = host::read_actor_text(world, actor);
    host::stop(world);
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .map(|message| message["payload"].clone())
        .find(|payload| payload["kind"] == "resume")
        .unwrap_or_else(|| panic!("no resume message\n{text}"))
        .to_string()
}

fn rewrite_mira(pack: &Path, from: &str, to: &str) {
    let path = pack.join("cast/mira.md");
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read mira: {err}"));
    let next = text.replacen(from, to, 1);
    assert_ne!(next, text, "Mira's door note was not rewritten");
    fs::write(&path, next).unwrap_or_else(|err| panic!("write mira: {err}"));
    crate::support::match_save_to_pack(pack);
}

#[then(expr = "the shop lists the oil and the rooms do not")]
fn the_shop_lists_the_oil(world: &mut World) {
    let pack = host::find_pack(world);
    let opened = spookery_engine::peek(pack).unwrap();
    let shop = opened.perceive(&Presence::default(), "rowan").unwrap();
    assert_eq!(shop.place.place_id, "docks_shop");
    assert_eq!(
        shop.items,
        vec![ItemStack {
            id: "lamp_oil".to_string(),
            count: 4,
            name: "Lamp oil".to_string(),
        }]
    );
    let rooms = opened.perceive(&Presence::default(), "mira").unwrap();
    assert_eq!(rooms.place.place_id, "mira_rooms");
    assert!(rooms.items.iter().all(|item| item.id != "lamp_oil"));
}
