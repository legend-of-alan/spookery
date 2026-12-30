use std::collections::BTreeSet;
use std::fs;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cucumber::{then, when};
use spookery_engine::testing::{read_act, replay_world};

use crate::support::{self, copy_pack};
use crate::World;

use super::host::{self, wait};

/// The host starts in a directory of its own, where it writes its log file.
#[when(expr = "the host listens on port 0")]
async fn the_host_listens_on_port_0(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let dir = support::create_fresh_dir("host-start");
    host::run_with_flags(world, &dir, &pack, &["--addr", "127.0.0.1:0"]).await;
    world.host_dir = dir;
}

#[then(
    expr = "the host names its log file in the directory it started in, and the file says the pack opened"
)]
async fn the_host_names_its_log_file(world: &mut World) {
    let host = host::find_live(world).process.as_ref();
    let host = host.unwrap_or_else(|| panic!("no host"));
    let file = wait_for_log_file(&host.stderr).await;
    let logs = fs::canonicalize(world.host_dir.join("logs"))
        .unwrap_or_else(|err| panic!("no logs/ where the host started: {err}"));
    assert_eq!(file.parent(), Some(logs.as_path()), "{}", file.display());
    let file_name = file.file_name().unwrap_or_default().to_string_lossy();
    assert!(
        file_name.starts_with("run-") && file_name.ends_with(".log"),
        "{file_name}"
    );
    let text = fs::read_to_string(&file).unwrap_or_else(|err| panic!("{}: {err}", file.display()));
    assert!(text.contains("pack opened"), "{text}");
}

/// Waits for the host's `logging to <path>` line on stderr and returns that file.
async fn wait_for_log_file(stderr: &Arc<Mutex<String>>) -> PathBuf {
    let stderr = wait::until("the log file's path", async || {
        let stderr = support::read_text(stderr);
        if stderr.ends_with('\n') {
            Ok(stderr)
        } else {
            Err(stderr)
        }
    })
    .await;
    let named = stderr
        .strip_prefix("logging to ")
        .and_then(|rest| rest.strip_suffix('\n'))
        .unwrap_or_else(|| panic!("no log path on stderr:\n{stderr}"));
    fs::canonicalize(named).unwrap_or_else(|err| panic!("{named}: {err}"))
}

#[then(expr = "the pack holds no log file")]
fn the_pack_holds_no_log_file(world: &mut World) {
    for (path, _) in support::read_files(host::find_pack(world)) {
        let is_log = path.extension().is_some_and(|extension| extension == "log");
        assert!(!is_log, "{}", path.display());
    }
}

#[then(expr = "the host reports the game port")]
fn the_host_reports_the_game_port(world: &mut World) {
    let live = host::find_live_mut(world);
    let stdout = live
        .process
        .as_ref()
        .map(|process| support::read_text(&process.stdout))
        .unwrap_or_default();
    let game_port = live.game_port;
    assert_eq!(host::parse_game_addr(&stdout).port(), game_port, "{stdout}");
    assert_ne!(game_port, 0, "{stdout}");
    assert_eq!(
        stdout
            .lines()
            .filter(|line| line.contains("\"kind\":\"listening\""))
            .count(),
        1,
        "{stdout}"
    );
    TcpStream::connect(("127.0.0.1", game_port)).unwrap_or_else(|err| panic!("game: {err}"));
}

#[when(expr = "two hosts listen on port 0 at the same time")]
async fn two_hosts_listen_on_port_0_at_the_same_time(world: &mut World) {
    let first_pack = host::find_pack(world).to_path_buf();
    let second_pack = copy_pack("docks", "ports-other");
    world.second_pack_dir = second_pack.clone();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let flags = ["--addr", "127.0.0.1:0"];
    let started_first = host::spawn(dir, &first_pack, &flags);
    let started_second = host::spawn(dir, &second_pack, &flags);
    let first = host::wait_until_listening(started_first).await;
    let second = host::wait_until_listening(started_second).await;
    let mut first_host = host::build_unconnected(&first_pack, first.game_addr);
    first_host.process = Some(first.process);
    let mut second_host = host::build_unconnected(&second_pack, second.game_addr);
    second_host.process = Some(second.process);
    world.live = Some(first_host);
    world.second_live = Some(Box::new(second_host));
}

#[then(expr = "the hosts report distinct addresses")]
fn the_hosts_report_distinct_addresses(world: &mut World) {
    let hosts = [host::find_live(world), find_second_live(world)];
    let ports = hosts.map(|live| live.game_port);
    let distinct: BTreeSet<u16> = ports.iter().copied().collect();
    assert_eq!(distinct.len(), 2, "{ports:?}");
    for port in &ports {
        TcpStream::connect(("127.0.0.1", *port))
            .unwrap_or_else(|err| panic!("connect {port}: {err}"));
    }
}

#[then(expr = "the hosts name different log files")]
async fn the_hosts_name_different_log_files(world: &mut World) {
    let mut files: Vec<PathBuf> = Vec::new();
    for live in [host::find_live(world), find_second_live(world)] {
        let process = live
            .process
            .as_ref()
            .unwrap_or_else(|| panic!("the host has no subprocess"));
        files.push(wait_for_log_file(&process.stderr).await);
    }
    assert_ne!(files[0], files[1]);
    for file in &files {
        let text =
            fs::read_to_string(file).unwrap_or_else(|err| panic!("{}: {err}", file.display()));
        assert_eq!(text.matches("pack opened").count(), 1, "{text}");
    }
}

#[when(expr = "each host runs its player's wait")]
async fn each_host_runs_its_players_wait(world: &mut World) {
    let first_pack = host::find_pack(world).to_path_buf();
    host::claim_rowan(world, &first_pack).await;
    let second_host = find_second_live_mut(world);
    host::connect_player(second_host, "rowan").await;
    run_wait(host::find_first_player(world), &first_pack).await;
    run_wait(&find_second_live(world).players[0], &world.second_pack_dir).await;
}

#[when(expr = "the first host stops")]
fn the_first_host_stops(world: &mut World) {
    host::stop(world);
}

#[then(expr = "the second host runs its player's next wait")]
async fn the_second_host_runs_its_players_next_wait(world: &mut World) {
    run_wait(&find_second_live(world).players[0], &world.second_pack_dir).await;
}

/// Rowan's player waits, and the journal of the host's `pack` comes to hold that act.
async fn run_wait(player: &host::PlayerClient, pack: &Path) {
    let read_last_act_round = || read_act(&replay_world(pack), "rowan").last_act_round;
    let round_before = read_last_act_round();
    let id = player.connection.send("wait", serde_json::json!({}));
    player.connection.wait_reply(&id).await;
    wait::until("rowan's wait in the journal", async || {
        let round = read_last_act_round();
        (round > round_before).then_some(()).ok_or(round)
    })
    .await;
}

fn find_second_live(world: &World) -> &host::Host {
    world
        .second_live
        .as_ref()
        .unwrap_or_else(|| panic!("no second host is listening"))
}

fn find_second_live_mut(world: &mut World) -> &mut host::Host {
    world
        .second_live
        .as_mut()
        .unwrap_or_else(|| panic!("no second host is listening"))
}
