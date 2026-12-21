#[path = "host/connection.rs"]
mod connection;

#[path = "host/journal.rs"]
mod journal;

#[path = "host/mcp.rs"]
mod mcp;

#[path = "host/pc.rs"]
mod pc;

#[path = "host/subprocess.rs"]
mod subprocess;

#[path = "host/test_thread.rs"]
mod test_thread;

#[path = "host/wait.rs"]
pub(crate) mod wait;

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::mcp_client::GmClient;

use crate::support;
use crate::World;

pub(crate) use connection::*;
pub(crate) use journal::*;
pub(crate) use mcp::*;
pub(crate) use pc::*;
pub(crate) use subprocess::*;
pub(crate) use test_thread::*;

pub struct Host {
    pub game_port: u16,
    pub players: Vec<PlayerClient>,
    pub(crate) gm: Option<GmClient>,
    /// The GM's connection on `/gm` on the game port, holding the GM claim.
    pub ws_gm: Option<Connection>,
    /// A player connection a step opened and did not claim with.
    pub unclaimed: Option<Connection>,
    /// A second GM connection on `/gm`, which opened while another held the GM claim or after.
    pub other_gm: Option<Box<Connection>>,
    /// The GM client that called `release` and has not been dropped.
    pub(crate) closed_gm: Option<GmClient>,
    /// Set when `call_status` opened a GM only to read claims.
    pub gm_probe: bool,
    pub mcp_port: u16,
    pub gm_text: Arc<Mutex<String>>,
    pub opened_save: Vec<u8>,
    /// The `state_rev` when the last PC was claimed.
    pub claimed_state_rev: u64,
    pub(crate) process: Option<support::Process>,
    /// A host `serve` runs in this process. Dropped last, so connections close first.
    pub in_process: Option<InProcess>,
}

pub(crate) fn find_live_mut(world: &mut World) -> &mut Host {
    world
        .live
        .as_mut()
        .unwrap_or_else(|| panic!("no host is listening"))
}

pub(crate) fn find_live(world: &World) -> &Host {
    world
        .live
        .as_ref()
        .unwrap_or_else(|| panic!("no host is listening"))
}

fn attach<'w>(
    world: &'w mut World,
    pack: &Path,
    game: SocketAddr,
    mcp_addr: SocketAddr,
) -> &'w mut Host {
    drop(world.live.take());
    world.live.insert(build_unconnected(pack, game, mcp_addr))
}

/// A host with no connections, listening on `game` and `mcp_addr` over `pack`.
pub(crate) fn build_unconnected(pack: &Path, game: SocketAddr, mcp_addr: SocketAddr) -> Host {
    let opened_save = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    Host {
        game_port: game.port(),
        players: Vec::new(),
        gm: None,
        ws_gm: None,
        unclaimed: None,
        other_gm: None,
        closed_gm: None,
        gm_probe: false,
        mcp_port: mcp_addr.port(),
        gm_text: Arc::new(Mutex::new(String::new())),
        opened_save,
        claimed_state_rev: 0,
        process: None,
        in_process: None,
    }
}

pub(crate) fn read_game_addr(world: &World) -> String {
    format!("127.0.0.1:{}", find_live(world).game_port)
}

pub(crate) fn read_mcp_addr(world: &World) -> String {
    format!("127.0.0.1:{}", find_live(world).mcp_port)
}

pub(crate) fn read_stdout(world: &World) -> String {
    let live = find_live(world);
    let process = live.process.as_ref().map(|process| &process.stdout);
    let in_process = live
        .in_process
        .as_ref()
        .map(|in_process| &in_process.stdout);
    process
        .or(in_process)
        .map(support::read_text)
        .unwrap_or_default()
}

pub(crate) async fn wait_stdout(world: &World, label: &str, done: impl Fn(&str) -> bool) -> String {
    wait::until(label, async || {
        let text = read_stdout(world);
        if done(&text) {
            Ok(text)
        } else {
            Err(text)
        }
    })
    .await
}

/// Every file under the pack's `state/` folder, or none before it exists.
pub(crate) fn read_state_files(pack: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let state_dir = pack.join("state");
    if state_dir.is_dir() {
        support::read_files(&state_dir)
    } else {
        Vec::new()
    }
}

pub(crate) fn find_pack(world: &World) -> &Path {
    world
        .pack
        .as_deref()
        .unwrap_or_else(|| panic!("no docks session"))
}

/// Appends `gm_brief: <brief>` to the pack's `pack.yaml` and matches the save to it.
pub(crate) fn append_gm_brief(pack: &Path, brief: &str) {
    let pack_yaml_path = pack.join("pack.yaml");
    let text =
        fs::read_to_string(&pack_yaml_path).unwrap_or_else(|err| panic!("read pack.yaml: {err}"));
    fs::write(
        &pack_yaml_path,
        format!("{}\ngm_brief: {brief}\n", text.trim_end()),
    )
    .unwrap();
    spookery_engine::testing::match_save_to_pack(pack);
}

/// The ids in `ids`, a JSON list that must be there, joined by `, `.
pub(crate) fn join_ids(ids: &serde_json::Value) -> String {
    let ids = ids
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {ids}"));
    let ids: Vec<&str> = ids.iter().filter_map(serde_json::Value::as_str).collect();
    ids.join(", ")
}
