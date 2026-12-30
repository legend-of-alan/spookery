//! Steps that run a `spook` process or read what it printed and how it exited.

use std::io::Write;

use cucumber::{then, when};

use super::host::{self, wait};
use crate::support;
use crate::World;

/// Hosts the pack and plays as `actor_id` with `flags`.
pub(crate) async fn play_as_pc(world: &mut World, actor_id: &str, flags: &[&str]) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    let addr = host::read_game_addr(world);
    let args = build_play_args(&addr, flags);
    let play = match &world.play_cache_dir {
        Some(cache_dir) => support::spawn_with_cache_dir(&args, cache_dir),
        None => support::spawn(&args),
    };
    world.play = Some(pick_pc(play, actor_id));
    let first_view = if flags.contains(&"--raw") {
        "\"kind\":\"actor_view\""
    } else {
        "You are in"
    };
    wait_play(world, first_view).await;
}

/// Starts `spook play` on `addr` with `flags`, and types `actor_id` at its picker the way a player
/// does.
pub(crate) fn spawn_play(addr: &str, actor_id: &str, flags: &[&str]) -> support::Process {
    pick_pc(support::spawn(&build_play_args(addr, flags)), actor_id)
}

fn build_play_args<'a>(addr: &'a str, flags: &[&'a str]) -> Vec<&'a str> {
    [&["play", "--addr", addr], flags].concat()
}

fn pick_pc(mut play: support::Process, actor_id: &str) -> support::Process {
    let stdin = play
        .stdin
        .as_mut()
        .unwrap_or_else(|| panic!("play stdin is closed"));
    writeln!(stdin, "{actor_id}").unwrap_or_else(|err| panic!("pick {actor_id}: {err}"));
    stdin.flush().unwrap_or_else(|err| panic!("flush: {err}"));
    play
}

/// Waits until play's stdout contains `needle`, and keeps it in `world.stdout`.
pub(crate) async fn wait_play(world: &mut World, needle: &str) {
    wait_play_until(world, |stdout| stdout.contains(needle), needle).await;
}

/// Waits until play's stdout satisfies `ready`, and keeps it in `world.stdout`.
pub(crate) async fn wait_play_until(world: &mut World, ready: impl Fn(&str) -> bool, label: &str) {
    let play = world.play.as_mut().unwrap_or_else(|| panic!("no play"));
    world.stdout = wait_until(play, ready, label).await;
}

/// Waits until `process`'s stdout satisfies `ready`, and returns it. Panics if the
/// process exits first.
pub(crate) async fn wait_until(
    process: &mut support::Process,
    ready: impl Fn(&str) -> bool,
    label: &str,
) -> String {
    wait::until(label, async || {
        let stdout = support::read_text(&process.stdout);
        if ready(&stdout) {
            return Ok(stdout);
        }
        let stderr = support::read_text(&process.stderr);
        if let Some(status) = process
            .child
            .try_wait()
            .unwrap_or_else(|err| panic!("try_wait: {err}"))
        {
            panic!("exited {status:?} before {label}\nstdout:\n{stdout}\nstderr:\n{stderr}");
        }
        Err(format!("stdout:\n{stdout}\nstderr:\n{stderr}"))
    })
    .await
}

/// Play's stdout so far, also kept in `world.stdout`.
pub(crate) fn capture_play_stdout(world: &mut World) -> String {
    let play = world.play.as_ref().unwrap_or_else(|| panic!("no play"));
    let text = support::read_text(&play.stdout);
    world.stdout = text.clone();
    text
}

/// Types `line` into play's stdin, as a player does.
pub(crate) fn write_play(world: &mut World, line: &str) {
    let play = world.play.as_mut().unwrap_or_else(|| panic!("no play"));
    let stdin = play
        .stdin
        .as_mut()
        .unwrap_or_else(|| panic!("play stdin is closed"));
    writeln!(stdin, "{line}").unwrap_or_else(|err| panic!("type: {err}"));
    stdin.flush().unwrap_or_else(|err| panic!("flush: {err}"));
}

#[when(expr = "play joins the session on a free loopback address")]
async fn play_joins_the_session_on_a_free_loopback_address(world: &mut World) {
    play_as_pc(world, "rowan", &[]).await;
}

#[when(expr = "play joins the session as {string}")]
async fn play_joins_the_session_as(world: &mut World, actor_id: String) {
    play_as_pc(world, &actor_id, &[]).await;
}

/// Hosts the pack in this process, on a paused clock, and plays as `actor_id`.
#[when(expr = "play joins a session on a paused clock as {string}")]
async fn play_joins_a_session_on_a_paused_clock(world: &mut World, actor_id: String) {
    let pack = host::find_pack(world).to_path_buf();
    host::serve_in_process(world, &pack).await;
    let addr = host::read_game_addr(world);
    world.play = Some(spawn_play(&addr, &actor_id, &[]));
    wait_play(world, "You are in").await;
}

#[when(expr = "play types {string} and a heartbeat runs it")]
async fn play_types_and_a_heartbeat_runs_it(world: &mut World, line: String) {
    const QUEUED: &str = "Your action is queued.";
    let queued_before = capture_play_stdout(world).matches(QUEUED).count();
    write_play(world, &line);
    let is_queued = |stdout: &str| stdout.matches(QUEUED).count() > queued_before;
    wait_play_until(world, is_queued, QUEUED).await;
    host::run_heartbeat(world).await;
}

#[when(expr = "play types {string}")]
fn play_types(world: &mut World, line: String) {
    write_play(world, &line);
}

#[then(expr = "play shows {string}")]
async fn play_shows(world: &mut World, text: String) {
    wait_play(world, &text).await;
}

/// Waits until play's stdout holds `text` `count` times, and fails on more.
#[then(expr = "play shows {string} {int} time(s)")]
async fn play_shows_count(world: &mut World, text: String, count: usize) {
    let label = format!("{text} {count} times");
    wait_play_until(
        world,
        |stdout| stdout.matches(&text).count() >= count,
        &label,
    )
    .await;
    assert_eq!(
        world.stdout.matches(&text).count(),
        count,
        "{}",
        world.stdout
    );
}

#[then(expr = "play shows no protocol JSON")]
fn play_shows_no_protocol_json(world: &mut World) {
    let stdout = capture_play_stdout(world);
    assert!(!stdout.contains('{'), "{stdout}");
    assert!(!stdout.contains("\"kind\""), "{stdout}");
}

#[then(expr = "the command exits {int}")]
fn the_command_exits(world: &mut World, code: i32) {
    assert_eq!(
        world.exit_code,
        Some(code),
        "stdout:\n{}\nstderr:\n{}",
        world.stdout,
        world.stderr
    );
}

#[then(expr = "stdout says {string}")]
fn stdout_says(world: &mut World, text: String) {
    assert_eq!(world.stdout.trim(), text, "{}", world.stdout);
}

#[then(expr = "a line of stdout says {string}")]
fn a_line_of_stdout_says(world: &mut World, line: String) {
    let is_printed = world.stdout.lines().any(|stdout_line| stdout_line == line);
    assert!(is_printed, "{}", world.stdout);
}

#[then(expr = "stdout is empty")]
fn stdout_is_empty(world: &mut World) {
    assert!(world.stdout.is_empty(), "{}", world.stdout);
}

#[then(expr = "stderr is empty")]
fn stderr_is_empty(world: &mut World) {
    assert!(world.stderr.is_empty(), "{}", world.stderr);
}

#[then(regex = r"^stderr is ([A-Z_]+)$")]
fn stderr_is(world: &mut World, reason: String) {
    assert_eq!(
        world.stderr.trim(),
        reason,
        "stdout:\n{}\nstderr:\n{}",
        world.stdout,
        world.stderr
    );
}
