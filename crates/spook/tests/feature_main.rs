use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Child;

use cucumber::writer::Stats;
use cucumber::World as _;

#[derive(Default, cucumber::World)]
pub struct World {
    pub pack: Option<PathBuf>,
    /// The refusals a verb or a round gave, as `actor CODE` entries or bare codes.
    pub refusals: String,
    /// The token a player's claim got back.
    pub claim_token: String,
    /// The token the GM's hello carried.
    pub gm_claim_token: String,
    /// The `seq` of the last message the GM read before its connection dropped.
    pub gm_last_seq: u64,
    /// The raw wire text a player connection or a GM tool call got last: a reply, a hello, or
    /// the messages a wait read.
    pub last_reply: String,
    /// The raw text of the last HTTP response, status line first.
    pub http_response: String,
    /// The text an MCP event stream opened with.
    pub event_stream_text: String,
    /// The tools `tools/list` gave the GM, each as JSON.
    pub gm_tools: Vec<serde_json::Value>,
    /// Whether the AI GM dialed the address it was given.
    pub is_ai_gm_dialed: bool,
    /// What queuing a verb gave: `queued` or the queued intent's target and verb, else the
    /// refusal as `CODE detail`.
    pub queue_result: String,
    /// The outcome of the roll a step read.
    pub roll_outcome: Option<spookery::protocol::Outcome>,
    /// The total the roll a step read had to reach to succeed.
    pub roll_success_at: i64,
    /// The round index before a scenario's player acts.
    pub round_index_before: u64,
    /// Rowan's position before a scenario's player acts.
    pub position_before: String,
    /// Rowan's vigor before and after a round's change, as rowan reads it.
    pub vigor_change: Option<(Option<i64>, Option<i64>)>,
    /// The text a later step expects stderr to contain.
    pub expected_stderr: String,
    /// The save's text, kept before a step rolls it back.
    pub save_before: String,
    /// The stdout of the first of two runs a step compares.
    pub first_stdout: String,
    /// The lines the GM said last, in order.
    pub said_lines: Vec<String>,
    /// A second pack `spook new` made, beside the first, that no command has touched.
    pub untouched_pack_dir: PathBuf,
    /// The directory a host was started in, where it writes its `logs/`.
    pub host_dir: PathBuf,
    /// A second pack copy, for a second host.
    pub second_pack_dir: PathBuf,
    /// A second host that runs beside `live`, on `second_pack_dir`.
    pub second_live: Option<Box<host::Host>>,
    /// A copy of the pack taken before a round.
    pub pack_before_round_dir: PathBuf,
    /// The round index once a player's speech turn ended.
    pub round_index_after_speech: u64,
    /// The round index once a player's travel turn ended.
    pub round_index_after_travel: u64,
    /// The requests the model stub got, in order.
    pub model_posts: Vec<String>,
    /// The observation of the model call a step read last.
    pub last_observation: serde_json::Value,
    /// What the AI GM process printed to stdout.
    pub ai_gm_stdout: String,
    /// The directory the `spook ai-gm` child ran in, where it writes its `logs/`.
    pub ai_gm_dir: PathBuf,
    /// The directory `spook agent-eval run` ran in: the out folder `runs`, the command's
    /// `logs/`, and for a case built in the scenario, its folder `docks_greeting` and its `pack`.
    pub agent_eval_dir: PathBuf,
    /// The id of each case `spook agent-eval run` ran, in the order it ran them.
    pub agent_eval_case_ids: Vec<String>,
    /// Each file of the case folder and its pack, with its bytes, read before an agent eval.
    pub case_files_before: Vec<(PathBuf, Vec<u8>)>,
    /// The port of the model stub a scenario's agent eval plays with.
    pub model_stub_port: u16,
    /// The requests that model stub got.
    #[allow(dead_code, reason = "only features_host runs an agent eval")]
    pub(crate) model_stub_log: Option<std::sync::Arc<std::sync::Mutex<scripted_gm::StubLog>>>,
    /// The requests a stub OTLP collector got, in order.
    #[allow(dead_code, reason = "only features_host runs a stub OTLP collector")]
    pub(crate) collector_log: Option<std::sync::Arc<std::sync::Mutex<scripted_gm::StubLog>>>,
    /// The requests the stub a collector redirects to got, in order.
    #[allow(dead_code, reason = "only features_host runs a stub OTLP collector")]
    pub(crate) redirect_target_log: Option<std::sync::Arc<std::sync::Mutex<scripted_gm::StubLog>>>,
    /// Each pack file's path and bytes, read before a command ran.
    pub pack_files_before: Vec<(PathBuf, Vec<u8>)>,
    /// The exit code of the last command.
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    /// A byte offset into a player's text: a later step reads what came after it.
    pub player_text_offset: usize,
    /// The `seq` of the last message a claim saw, sent back as `last_seq`.
    pub last_seq: u64,
    /// The MCP port a step connects to.
    pub mcp_port: u16,
    pub host_text_offset: usize,
    pub wren_text_offset: usize,
    /// The player text a step's line added since its offset.
    pub player_text_since_offset: String,
    /// The `claimed` reply of a pick, before any claim by token.
    pub pc_picked_reply: serde_json::Value,
    pub silent_closed: bool,
    pub flood_paced: usize,
    pub flood_refilled: usize,
    pub flood_other_at: usize,
    pub now_bytes: Vec<u8>,
    pub state_files: Vec<(PathBuf, Vec<u8>)>,
    pub(crate) play: Option<support::Process>,
    #[allow(dead_code, reason = "a drop guard; only features_host spawns these plays")]
    pub(crate) plays: Vec<support::Process>,
    #[allow(dead_code, reason = "only features_host runs the gm terminal")]
    pub(crate) gm: Option<support::Process>,
    pub summary: Vec<String>,
    pub seen: Vec<(String, Vec<String>)>,
    pub shown_texts: Vec<(String, String)>,
    pub live: Option<host::Host>,
    pub children: Vec<Child>,
    pub listeners: Vec<TcpListener>,
    /// Who is present for each pack copy's rounds.
    pub presences: Vec<(PathBuf, spookery_engine::Presence)>,
    pub(crate) http_gm: Option<mcp_client::GmClient>,
    /// An MCP session opened over plain HTTP, and its event streams.
    pub(crate) mcp_session: Option<mcp_client::RawSession>,
    /// The host the WebSocket GM connects to, beside `live`, and the pack copy it runs.
    pub ws_host: Option<(host::Subprocess, PathBuf)>,
    /// A recorded session's lines, each one message a connection sent or got.
    pub recorded: Vec<serde_json::Value>,
    /// The connections a recorded session was replayed on, by the name the recording gives each.
    pub replayed: Vec<(String, host::Connection)>,
    /// Where this build's own recording of the replayed session was written.
    pub own_recording_path: PathBuf,
    /// The scripted model a scenario's AI GM plays with.
    pub model: scripted_gm::ScriptedModel,
    /// The AI GM once it connects, run in this process.
    pub ai_gm: Option<scripted_gm::AiGm>,
    /// The proxy the AI GM or the `spook gm` terminal connects through, when a step can drop its
    /// connections.
    pub gm_proxy: Option<scripted_gm::DroppingProxy>,
    /// World time before a scenario's player acts.
    pub world_time_before_ticks: u64,
    /// The world times of the rounds a scenario's player heard.
    pub round_ticks: Vec<u64>,
    /// What `Rowan plays` showed Rowan.
    pub rowan_last_round_changes: Vec<spookery_protocol::ChangeView>,
    /// The journal after each checkpoint a trimming session committed.
    pub journals_at_checkpoints: Vec<JournalAtCheckpoint>,
    /// The file a step injected a fault for.
    pub injected_fault_path: PathBuf,
    /// The bytes of `state/journal/base.yaml` a step remembered.
    pub base_bytes: Vec<u8>,
    /// The directory the last `spook fork` wrote, or was refused.
    pub fork_dir: PathBuf,
    /// What was at the fork's directory before a refused `spook fork`.
    pub fork_dir_contents_before: Option<Vec<(PathBuf, Vec<u8>)>>,
    /// The clock's Unix seconds when the last `spook fork` started and when it ended.
    pub fork_run_unix_secs: (u64, u64),
    /// Each save text a step remembered, with the round it was taken after.
    pub remembered_save_texts: Vec<(u64, String)>,
    /// Where an operator moved the live pack aside before forking it back.
    pub moved_pack_dir: PathBuf,
}

/// The journal right after a checkpoint.
pub struct JournalAtCheckpoint {
    /// The round the checkpoint ended.
    pub round_index: u64,
    /// The round indexes the bundles held, oldest first.
    pub kept_round_indexes: Vec<u64>,
    /// How many bundle and checkpoint files there were.
    pub file_count: usize,
}

impl std::fmt::Debug for World {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("World").finish_non_exhaustive()
    }
}

/// The folders under `tests/features` the host program runs. The world program runs everything else there.
const HOST: &[&str] = &[
    "agent_eval",
    "cli",
    "digest",
    "game_port",
    "host",
    "limits",
    "loopback",
    "mcp",
    "new",
    "speech",
];

/// The folders and loose feature files under `tests/features` this program runs.
fn list_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir("tests/features")
        .unwrap_or_else(|err| panic!("read tests/features: {err}"))
        .map(|entry| entry.unwrap_or_else(|err| panic!("read tests/features: {err}")).path())
        .filter(|path| path.is_dir() || path.extension().is_some_and(|ext| ext == "feature"))
        .filter(|path| runs(&path.file_name().unwrap().to_string_lossy()))
        .collect();
    dirs.sort();
    dirs
}

fn read_scenario_limit() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8)
}

fn tear_down(world: &mut World) {
    world.http_gm.take();
    world.mcp_session.take();
    drop(world.live.take());
    drop(world.second_live.take());
    if !world.second_pack_dir.as_os_str().is_empty() {
        let _ = std::fs::remove_dir_all(&world.second_pack_dir);
    }
    world.ai_gm.take();
    if let Some((host, pack)) = world.ws_host.take() {
        drop(host);
        let _ = std::fs::remove_dir_all(pack);
    }
    world.listeners.clear();
    world.presences.clear();
    for mut child in world.children.drain(..) {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(pack) = world.pack.take() {
        let _ = std::fs::remove_dir_all(pack);
    }
}

async fn run_dir(dir: &Path) -> bool {
    let writer = World::cucumber()
        .max_concurrent_scenarios(4)
        .fail_on_skipped()
        .after(|_, _, _, _, world| {
            if let Some(world) = world {
                tear_down(world);
            }
            Box::pin(async {})
        })
        .run(dir)
        .await;
    writer.execution_has_failed()
}

fn main() {
    let limit = read_scenario_limit();
    let dirs = list_dirs();
    let failed = std::sync::atomic::AtomicBool::new(false);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let workers = limit.min(dirs.len().max(1));
        for _ in 0..workers {
            scope.spawn(|| {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(4)
                    .enable_all()
                    .build()
                    .unwrap_or_else(|err| panic!("runtime: {err}"));
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(dir) = dirs.get(index) else {
                        break;
                    };
                    if runtime.block_on(run_dir(dir)) {
                        failed.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
    });
    if failed.load(std::sync::atomic::Ordering::Relaxed) {
        std::process::exit(1);
    }
}
