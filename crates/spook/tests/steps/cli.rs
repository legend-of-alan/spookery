use std::io::Write;

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use spookery_engine::Meter;
use spookery_engine::{entity, testing::match_save_to_pack};

use crate::support;
use crate::World;

use super::host::{self, wait};
use super::pack_copy::{a_docks_session, add_verb, replace_in_file};
use super::process::{capture_play_stdout, play_as_pc, spawn_play, wait_play, wait_play_until};
use crate::support::edit_save;

/// The blank-line separated blocks of a step's docstring.
pub(crate) fn split_blocks(step: &Step) -> Vec<&str> {
    let text = step.docstring.as_deref().unwrap_or_default();
    text.trim().split("\n\n").collect()
}

#[when(expr = "the operator asks spook for help")]
async fn the_operator_asks_spook_for_help(world: &mut World) {
    host::run(world, &["--help"]).await;
}

#[when(expr = "the operator asks the {string} command for help")]
async fn the_operator_asks_a_command_for_help(world: &mut World, command: String) {
    let mut args: Vec<&str> = command.split_whitespace().collect();
    args.push("--help");
    host::run(world, &args).await;
}

#[when(expr = "the operator runs spook with the arguments {string}")]
async fn the_operator_runs_spook_with_the_arguments(world: &mut World, arguments: String) {
    let args: Vec<&str> = arguments.split_whitespace().collect();
    host::run(world, &args).await;
}

#[when(expr = "the operator runs spook round")]
async fn the_operator_runs_spook_round(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["round", pack.to_str().unwrap()]).await;
}

#[when(expr = "the operator passes {string} as --addr {word} {word}")]
async fn the_operator_passes_an_address_before_or_after_a_command(
    world: &mut World,
    addr: String,
    placement: String,
    command: String,
) {
    let pack = host::find_pack(world).to_path_buf();
    let addr_args = ["--addr", addr.as_str()];
    let command_args = [command.as_str()];
    let (leading_args, trailing_args): (&[&str], &[&str]) = match placement.as_str() {
        "after" => (&command_args, &addr_args),
        "before" => (&addr_args, &command_args),
        other => panic!("unknown placement {other}"),
    };
    host::run(world, &[leading_args, trailing_args].concat()).await;
    if world.exit_code == Some(2) {
        let pack_args = [pack.to_str().unwrap()];
        host::run(world, &[leading_args, trailing_args, &pack_args].concat()).await;
    }
}

#[then(expr = "stdout shows usage")]
fn stdout_shows_usage(world: &mut World) {
    assert!(world.stdout.contains("Usage:"), "{}", world.stdout);
}

#[then(expr = "stderr shows usage")]
fn stderr_shows_usage(world: &mut World) {
    assert!(world.stderr.contains("Usage:"), "{}", world.stderr);
    assert_ne!(world.stderr.trim(), "NOT_IN_SPEC", "{}", world.stderr);
}

#[then(expr = "stderr shows the invalid value {word}")]
fn stderr_shows_the_invalid_value(world: &mut World, value: String) {
    let invalid = format!("invalid value '{value}'");
    assert!(world.stderr.contains(&invalid), "{}", world.stderr);
}

#[then(expr = "stdout names the default loopback address")]
fn stdout_names_the_default_loopback_address(world: &mut World) {
    assert!(world.stdout.contains("127.0.0.1:9737"), "{}", world.stdout);
}

#[when(expr = "play joins the session with --plain")]
async fn play_joins_the_session_with_plain(world: &mut World) {
    play_as_pc(world, "rowan", &["--plain"]).await;
}

#[when(expr = "play joins the session with raw messages")]
async fn play_joins_the_session_with_raw_messages(world: &mut World) {
    play_as_pc(world, "rowan", &["--raw"]).await;
}

#[when(expr = "play says {string}")]
fn play_says(world: &mut World, text: String) {
    let play = world.play.as_mut().unwrap_or_else(|| panic!("no play"));
    let stdin = play
        .stdin
        .as_mut()
        .unwrap_or_else(|| panic!("play stdin is closed"));
    writeln!(stdin, "say {text}").unwrap_or_else(|err| panic!("say: {err}"));
    stdin.flush().unwrap_or_else(|err| panic!("flush: {err}"));
}

#[when(expr = "another play picks {word} on that session")]
async fn another_play_picks_on_that_session(world: &mut World, pc: String) {
    let port = host::find_live_mut(world).game_port;
    run_play_picking(world, &format!("127.0.0.1:{port}"), &pc).await;
}

/// Runs play on `addr`, picks `pc`, and keeps its exit code and output once it exits.
pub(crate) async fn run_play_picking(world: &mut World, addr: &str, pc: &str) {
    let mut play = spawn_play(addr, pc, &[]);
    let (status, stdout, stderr) = play.wait_with_output().await;
    world.exit_code = status.code();
    world.stdout = stdout;
    world.stderr = stderr;
}

#[then(expr = "play shows each of these blocks:")]
async fn play_shows_each_block(world: &mut World, step: &Step) {
    for block in split_blocks(step) {
        wait_play(world, block).await;
    }
}

#[then(expr = "play does not show {string}")]
fn play_does_not_show(world: &mut World, text: String) {
    let stdout = capture_play_stdout(world);
    assert!(!stdout.contains(&text), "{stdout}");
}

#[then(expr = "play does not show the line {string}")]
fn play_does_not_show_the_line(world: &mut World, text: String) {
    let stdout = capture_play_stdout(world);
    assert!(stdout.lines().all(|line| line != text), "{stdout}");
}

#[then(expr = "play's error shows {string}")]
async fn play_error_shows(world: &mut World, text: String) {
    let play = world.play.as_ref().unwrap_or_else(|| panic!("no play"));
    world.stderr = wait::until(&text, async || {
        let stderr = support::read_text(&play.stderr);
        if stderr.contains(&text) {
            Ok(stderr)
        } else {
            Err(stderr)
        }
    })
    .await;
}

#[then(expr = "play shows the claim's view right after claimed")]
async fn play_shows_the_claims_view_right_after_claimed(world: &mut World) {
    wait_play(world, "\"kind\":\"actor_view\"").await;
    let stdout = capture_play_stdout(world);
    let kinds: Vec<String> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|message| message["payload"]["kind"].as_str().map(str::to_string))
        .collect();
    let claimed_index = kinds
        .iter()
        .position(|kind| kind == "claimed")
        .unwrap_or_else(|| panic!("no claimed message\n{stdout}"));
    assert_eq!(
        kinds.get(claimed_index + 1).map(String::as_str),
        Some("actor_view"),
        "{stdout}"
    );
}

#[then(expr = "play shows the door note once as a sentence")]
async fn play_shows_the_door_note_once_as_a_sentence(world: &mut World) {
    let note = "Back at dusk. Oil on the shelf.";
    wait_play(world, &format!("Notes:\n{note}")).await;
    let stdout = capture_play_stdout(world);
    assert_eq!(stdout.matches(note).count(), 1, "{stdout}");
    assert!(!stdout.contains("note_mira_door"), "{stdout}");
    assert!(!stdout.contains("note "), "{stdout}");
}

#[then(expr = "the next view shows the door note only under Notes")]
async fn the_next_view_shows_the_door_note_only_under_notes(world: &mut World) {
    let note = "Back at dusk. Oil on the shelf.";
    wait_play_until(
        world,
        |stdout| stdout.matches("You are in").count() >= 2,
        "a second You are in",
    )
    .await;
    let stdout = capture_play_stdout(world);
    let second = stdout
        .match_indices("You are in")
        .nth(1)
        .map(|(index, _)| index)
        .unwrap_or_else(|| panic!("no second area\n{stdout}"));
    let head = &stdout[..second];
    let gap = head
        .rfind("Exits:")
        .map(|index| &head[index..])
        .unwrap_or(head);
    assert!(
        !gap.contains(note) && !gap.contains("Assassination debt"),
        "a digest row sits above the area\n{stdout}"
    );
    let update = &stdout[second..];
    assert!(update.contains(&format!("Notes:\n{note}")), "{stdout}");
    assert_eq!(update.matches(note).count(), 1, "{stdout}");
}

#[then(expr = "play shows earlier speech under one heading")]
fn play_shows_earlier_speech_under_one_heading(world: &mut World) {
    let shown = capture_play_stdout(world);
    let (picker, stdout) = shown.split_at(shown.find("Earlier:").unwrap_or(0));
    assert!(picker.starts_with("Choose a character:\n"), "{shown}");
    let earlier = "\
Earlier:
You: hello Briar

";
    assert!(stdout.starts_with(earlier), "{stdout}");
    assert_eq!(stdout.matches("Earlier:").count(), 1, "{stdout}");
    assert_eq!(stdout.matches("You: hello Briar").count(), 1, "{stdout}");
    let live = &stdout[earlier.len()..];
    assert!(live.starts_with("You are in Docks Shop."), "{stdout}");
}

#[then(expr = "stderr shows {string}")]
fn stderr_shows(world: &mut World, text: String) {
    assert_eq!(world.stderr.trim(), text, "{}", world.stderr);
    assert_eq!(
        world.stderr.lines().count(),
        text.lines().count(),
        "{}",
        world.stderr
    );
}

#[then(expr = "stdout shows the picker:")]
fn stdout_shows_the_picker(world: &mut World, step: &Step) {
    let picker = step.docstring.as_deref().unwrap_or_default().trim();
    assert!(world.stdout.contains(picker), "{}", world.stdout);
}

#[then(expr = "stderr has no protocol JSON")]
fn stderr_has_no_protocol_json(world: &mut World) {
    assert!(!world.stderr.contains('{'), "{}", world.stderr);
    assert!(!world.stderr.contains("\"kind\""), "{}", world.stderr);
}

#[given(expr = "a docks session where harbormouse's might is 40")]
fn harbormouses_might_is_40(world: &mut World) {
    a_docks_session(world);
    edit_save(host::find_pack(world), |now| {
        let might = Meter {
            base: 40,
            offset: 0,
        };
        now.get_mut::<Meter>(&entity::Id::Actor("harbormouse".into()))
            .set("might", Some(might))
            .unwrap();
    });
}

#[given(expr = "a docks session where a chant takes 20 ticks")]
fn a_chant_takes_20_ticks(world: &mut World) {
    a_docks_session(world);
    let pack = host::find_pack(world).to_path_buf();
    add_verb(
        &pack,
        "  - id: chant\n    when:\n      verb: chant\n    cost:\n      ticks: 20\n    do: []\n",
    );
    match_save_to_pack(&pack);
}

#[when(expr = "another player holds rowan")]
async fn another_player_holds_rowan(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::claim_actor(world, &pack, "rowan").await;
}

/// Rowan's wait plays one round, and Rowan reads its `round` message.
#[when(expr = "rowan waits")]
async fn rowan_waits(world: &mut World) {
    host::send_actor_line(world, "rowan", "wait", "\"kind\":\"round\"").await;
}

#[given(expr = "a docks session where hp has no name")]
fn hp_has_no_name(world: &mut World) {
    a_docks_session(world);
    let meters = host::find_pack(world).join("rules/meters.yaml");
    replace_in_file(&meters, "    name: Health\n", "");
    spookery_engine::migrate_pack(host::find_pack(world)).unwrap_or_else(|err| panic!("{err}"));
}

#[given(expr = "a docks session where a spill leaves Briar a note and costs Briar 1 hp")]
fn a_spill_leaves_briar_a_note(world: &mut World) {
    a_docks_session(world);
    let pack = host::find_pack(world).to_path_buf();
    add_verb(
        &pack,
        "  - id: spill\n    when:\n      verb: spill\n    do:\n      - note:\n          id: note_sealed_name\n          to:\n            - briar\n          text: the sealed name\n      - flag:\n          of: world\n          id: sealed_name_spilled\n          value: true\n      - meter:\n          of: briar\n          id: hp\n          add: -1\n",
    );
    match_save_to_pack(&pack);
}

#[given(expr = "a docks session where a sip costs harbormouse a tonic and gives Bram one")]
fn a_sip_gives_bram_a_tonic(world: &mut World) {
    a_docks_session(world);
    let pack = host::find_pack(world).to_path_buf();
    add_verb(
        &pack,
        "  - id: sip\n    when:\n      verb: sip\n    cost:\n      items:\n        tonic: 1\n    do:\n      - item:\n          of: bram\n          id: tonic\n          add: 1\n",
    );
    match_save_to_pack(&pack);
}

#[given(expr = "a docks session where a juggle gains harbormouse a tonic and gives it back")]
fn a_juggle_gives_the_tonic_back(world: &mut World) {
    a_docks_session(world);
    let pack = host::find_pack(world).to_path_buf();
    add_verb(
        &pack,
        "  - id: juggle\n    when:\n      verb: juggle\n    do:\n      - item:\n          of: harbormouse\n          id: tonic\n          add: 1\n      - item:\n          of: harbormouse\n          id: tonic\n          add: -1\n",
    );
    match_save_to_pack(&pack);
}
