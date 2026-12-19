//! The `spook` command for one loopback host.

mod create;
mod telemetry;

#[cfg(feature = "host")]
use std::fs;
#[cfg(feature = "client")]
use std::io::IsTerminal;
use std::net::SocketAddr;
#[cfg(feature = "host")]
use std::path::Path;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// `--version`: the release workflow sets `SPOOK_RELEASE` to the tag and commit, as
/// `alpha-2026.11.14 (97960932)`. A local build shows the Cargo version.
const VERSION: &str = match option_env!("SPOOK_RELEASE") {
    Some(release) => release,
    None => env!("CARGO_PKG_VERSION"),
};

/// Hosts one pack on loopback.
#[derive(Parser)]
#[command(name = "spook", version = VERSION)]
struct Cli {
    /// Loopback address. `127.0.0.1` means port 9737. On `run`, port 0 lets the OS choose.
    #[arg(long, global = true, default_value = "127.0.0.1:9737")]
    addr: String,

    #[command(subcommand)]
    command: Command,
}

/// The `--trim-after` flag of `spook run` and `spook round`.
#[cfg(feature = "host")]
#[derive(clap::Args)]
struct JournalTrim {
    /// Keep at least the last ROUNDS rounds in the journal, and remove older whole bundles at
    /// each checkpoint. Without it every round is kept.
    #[arg(long = "trim-after", value_name = "ROUNDS")]
    trim_after: Option<std::num::NonZeroU64>,
}

#[derive(Subcommand)]
enum Command {
    /// Listen for players and the GM.
    ///
    /// A second Ctrl+C exits at once when shutdown hangs.
    #[cfg(feature = "host")]
    Run {
        /// Pack directory.
        pack: PathBuf,
        /// MCP endpoint address. Defaults to the game port plus one. Port 0 lets the OS choose.
        #[arg(long = "mcp-addr", value_name = "127.0.0.1:<port>")]
        mcp_addr: Option<String>,
        #[command(flatten)]
        journal_trim: JournalTrim,
    },
    /// Play a PC. At a terminal it opens the game window. Piped, it prints lines.
    #[cfg(feature = "client")]
    Play {
        /// Print each protocol message as one JSON line. Implies `--plain`.
        #[arg(long)]
        raw: bool,
        /// Print plain lines even at a terminal.
        #[arg(long)]
        plain: bool,
    },
    /// Be the GM.
    #[cfg(feature = "client")]
    Gm {
        /// Print each protocol message as one JSON line.
        #[arg(long)]
        raw: bool,
    },
    /// Have the model be the GM on the game port.
    #[cfg(feature = "client")]
    #[command(name = "ai-gm")]
    AiGm,
    /// Commit one round on the pack.
    #[cfg(feature = "host")]
    Round {
        /// Pack directory.
        pack: PathBuf,
        #[command(flatten)]
        journal_trim: JournalTrim,
    },
    /// Print the host digest.
    #[cfg(feature = "host")]
    Status {
        /// Pack directory.
        pack: PathBuf,
    },
    /// Store the current pack hash in the save.
    #[cfg(feature = "host")]
    Migrate {
        /// Pack directory.
        pack: PathBuf,
    },
    /// Replay the journal and byte-compare `save.yaml`.
    #[cfg(feature = "host")]
    Verify {
        /// Pack directory.
        pack: PathBuf,
        /// Directory whose `state/save.yaml` is the replay base.
        #[arg(long)]
        from: Option<PathBuf>,
        /// Check for missing lines and replay only the latest bundle.
        #[arg(long)]
        quick: bool,
    },
    /// Report pack problems and write nothing.
    #[cfg(feature = "host")]
    Check {
        /// Print problems as one JSON array on stdout.
        #[arg(long)]
        json: bool,
        /// Print each rule id in the resolved order.
        #[arg(long)]
        rules: bool,
        /// Pack directory.
        pack: PathBuf,
    },
    /// Write a new pack holding the pack's files and its world as it stood after a round.
    #[cfg(feature = "host")]
    Fork {
        /// Pack directory. It is only read.
        pack: PathBuf,
        /// The round whose world the new pack starts from.
        #[arg(value_name = "ROUND")]
        round_index: u64,
        /// Directory to create, outside the pack. An existing non-empty directory is refused.
        #[arg(value_name = "DIR")]
        dir: PathBuf,
    },
    /// Print past rounds as text, one event on each line, with the rule behind each effect.
    #[cfg(feature = "host")]
    Trace {
        /// Pack directory. It is only read.
        pack: PathBuf,
        /// The first round to print.
        #[arg(value_name = "FROM")]
        from: u64,
        /// The last round to print. Defaults to FROM. A round past the tip ends at the tip.
        #[arg(value_name = "TO")]
        to: Option<u64>,
    },
    /// Run frozen cases through the model GM and keep what it saw and said.
    #[cfg(feature = "agent-eval")]
    #[command(name = "agent-eval", subcommand)]
    AgentEval(AgentEvalCommand),
    /// Write a minimal pack and print the next commands.
    New {
        /// Directory to create. An existing non-empty directory is refused.
        #[arg(value_name = "DIR")]
        dir: PathBuf,
    },
}

/// The subcommands of `spook agent-eval`.
#[cfg(feature = "agent-eval")]
#[derive(Subcommand)]
enum AgentEvalCommand {
    /// Run each case's players' lines through the model GM, and write each trial's transcript
    /// and result under DIR.
    Run {
        /// Case folders, each with `case.json` and `seats.jsonl`. They are only read.
        #[arg(value_name = "CASE", required = true)]
        case_dirs: Vec<PathBuf>,
        /// Out folder to write each trial's folder into.
        #[arg(long = "out", value_name = "DIR")]
        out_dir: PathBuf,
        /// How many times to run each case.
        #[arg(long = "trials", value_name = "N", default_value = "3")]
        trial_count: std::num::NonZeroU32,
        /// The longest one trial may take before it ends as timed_out.
        #[arg(long = "timeout-secs", value_name = "S", default_value = "120")]
        timeout_secs: std::num::NonZeroU64,
    },
    /// Have the judge model pick the better GM of two out folders on each trial both hold and
    /// on each case's two sets of trials, in both orders, print the table and write the report
    /// to FILE.
    Compare {
        /// Side A's out folder from `agent-eval run`. It is only read.
        #[arg(value_name = "A_DIR")]
        a_dir: PathBuf,
        /// Side B's out folder from `agent-eval run`. It is only read.
        #[arg(value_name = "B_DIR")]
        b_dir: PathBuf,
        /// The JSON report to write.
        #[arg(long = "out", value_name = "FILE")]
        out_path: PathBuf,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(exit) = dispatch(cli).await {
        eprintln!("{exit}");
        std::process::exit(1);
    }
}

/// Waits for Ctrl+C, or on Windows for Ctrl+C or Ctrl+Break.
#[cfg(feature = "host")]
async fn wait_for_interrupt() -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let mut ctrl_break = tokio::signal::windows::ctrl_break()?;
        tokio::select! {
            ctrl_c = tokio::signal::ctrl_c() => ctrl_c,
            _ = ctrl_break.recv() => Ok(()),
        }
    }
    #[cfg(not(windows))]
    tokio::signal::ctrl_c().await
}

/// The first and last round of a stretch, said as `round 4 was` or `rounds 11-15 were`.
#[cfg(feature = "host")]
fn render_rounds((first, last): (u64, u64)) -> String {
    if first == last {
        format!("round {first} was")
    } else {
        format!("rounds {first}-{last} were")
    }
}

/// The refusal of a round the journal does not hold.
#[cfg(feature = "host")]
fn render_round_outside_journal(round_index: u64) -> String {
    format!("round {round_index} is not in the journal [NOT_IN_SPEC]")
}

async fn dispatch(cli: Cli) -> Result<(), String> {
    let addr = parse_loopback(&cli.addr)?;
    #[cfg_attr(not(feature = "host"), expect(unused_variables))]
    let (log_path, _exporter) = init_telemetry(&cli.command)?;
    match cli.command {
        #[cfg(feature = "host")]
        Command::Run {
            pack,
            mcp_addr,
            journal_trim,
        } => {
            let mcp_addr = parse_mcp_addr(mcp_addr)?;
            let lock = spookery_engine::lock::take(&pack).map_err(|e| e.to_string())?;
            let mut session =
                spookery_engine::startup::resume(&pack, lock).map_err(|e| e.to_string())?;
            session.set_trim_after(journal_trim.trim_after);
            if let Some(log_path) = &log_path {
                eprintln!("logging to {}", log_path.display());
            }
            let mut config = spookery_host::Config::new(addr);
            config.mcp_addr = mcp_addr;
            config.out = Box::new(std::io::stdout());
            let interrupt = tokio::spawn(wait_for_interrupt());
            let shutdown = async {
                if let Err(err) = interrupt
                    .await
                    .map_err(std::io::Error::from)
                    .and_then(|r| r)
                {
                    eprintln!("{err}");
                }
                tokio::spawn(async {
                    let _ = wait_for_interrupt().await;
                    std::process::exit(130);
                });
            };
            spookery_host::serve(session, config, shutdown)
                .await
                .map_err(|e| e.to_string())
        }
        #[cfg(feature = "client")]
        Command::Play { raw, plain } => {
            let mut terminal = if is_window_mode(raw, plain) {
                spookery::terminal::Terminal::window().map_err(|err| err.to_string())?
            } else {
                spookery::terminal::Terminal::plain(raw)
            };
            let run_result = spookery::player::run(addr, &mut terminal).await;
            drop(terminal);
            if let Ok(spookery::player::ExitReason::HostClosed) = run_result {
                eprintln!("host closed");
            }
            run_result.map(drop).map_err(|err| err.to_string())
        }
        #[cfg(feature = "client")]
        Command::Gm { raw } => spookery::gm::run(addr, raw)
            .await
            .map_err(|err| err.to_string()),
        #[cfg(feature = "client")]
        Command::AiGm => {
            let model = spookery_model::http_model::Settings::from_env()
                .and_then(spookery_model::http_model::HttpModel::new)?;
            spookery::ai_gm::run(addr, model, std::io::stderr())
                .await
                .map_err(|err| err.to_string())
        }
        #[cfg(feature = "host")]
        Command::Round { pack, journal_trim } => {
            let lock = spookery_engine::lock::take(&pack).map_err(|e| e.to_string())?;
            let mut session =
                spookery_engine::startup::resume(&pack, lock).map_err(|e| e.to_string())?;
            session.set_trim_after(journal_trim.trim_after);
            if let Some(divergence) = session.divergence() {
                println!("{}", divergence.render_live_report());
            }
            let presence = spookery_engine::Presence::default();
            (session.commit_round(&presence)).map_err(|e| e.to_string())?;
            let close_divergence =
                spookery_engine::startup::close(&mut session).map_err(|e| e.to_string())?;
            if let Some(divergence) = close_divergence {
                println!("{}", divergence.render_live_report());
            }
            Ok(())
        }
        #[cfg(feature = "host")]
        Command::Status { pack } => {
            let text = spookery_engine::peek_digest(&pack).map_err(|e| e.to_string())?;
            print!("{text}");
            Ok(())
        }
        #[cfg(feature = "host")]
        Command::Migrate { pack } => {
            let report = spookery_engine::migrate_pack(&pack).map_err(|e| e.to_string())?;
            if let Some(rounds) = report.unverified_rounds {
                println!("{} not verified", render_rounds(rounds));
            }
            Ok(())
        }
        #[cfg(feature = "host")]
        Command::Verify { pack, from, quick } => {
            if quick && from.is_some() {
                return Err("verify --quick does not take --from".into());
            }
            let report = if quick {
                spookery_engine::verification::journal::run_quick(&pack)
            } else {
                spookery_engine::verification::journal::run(&pack, from.as_deref())
            }
            .map_err(|e| e.to_string())?;
            println!(
                "replayed {} lines, state_rev {}",
                report.change_line_count, report.state_rev
            );
            if let Some(rounds) = report.unplayed_rounds {
                println!(
                    "{} not played again: the pack changed after them",
                    render_rounds(rounds)
                );
            }
            if let Some(rounds) = report.unverified_rounds {
                println!("{} not verified", render_rounds(rounds));
            }
            Ok(())
        }
        #[cfg(feature = "host")]
        Command::Check { pack, json, rules } => {
            let mut found = spookery_engine::check::run(&pack);
            if rules && found.is_empty() {
                let defs = spookery_engine::loader::run(&pack).map_err(|diagnostics| {
                    spookery_engine::diagnostic::find_reason(&diagnostics).to_string()
                })?;
                for id in defs.rules.list_ids_in_order() {
                    println!("{id}");
                }
                return Ok(());
            }
            if json {
                found.sort_by(|left, right| {
                    left.file
                        .cmp(&right.file)
                        .then(left.line.cmp(&right.line))
                        .then(left.key_path.cmp(&right.key_path))
                });
                println!(
                    "{}",
                    serde_json::to_string(&found).expect("diagnostic json")
                );
            } else if found.is_empty() {
                println!("no problems");
            } else {
                for item in &found {
                    eprintln!("{item}");
                }
            }
            if found.iter().any(spookery_engine::Diagnostic::is_error) {
                std::process::exit(1);
            }
            Ok(())
        }
        #[cfg(feature = "host")]
        Command::Fork {
            pack,
            round_index,
            dir,
        } => {
            refuse_dir_inside_pack(&pack, &dir)?;
            let now_unix_secs = spookery_host::read_clock_unix_secs();
            let fork = spookery_engine::fork::build(&pack, round_index, now_unix_secs)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| render_round_outside_journal(round_index))?;
            create::pack(&dir, &fork.files).map_err(|e| e.to_string())?;
            let dir_text = dir.display();
            println!("forked world at round {} into {dir_text}", fork.round_index);
            println!("edit the rules, run spook migrate in {dir_text}, then spook run {dir_text}");
            Ok(())
        }
        #[cfg(feature = "host")]
        Command::Trace { pack, from, to } => {
            let to = to.unwrap_or(from);
            let report = spookery_engine::verification::trace::run(&pack, from, to)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| {
                    if from == to {
                        render_round_outside_journal(from)
                    } else {
                        format!(
                            "rounds {from} to {to} are not a span the journal holds [NOT_IN_SPEC]"
                        )
                    }
                })?;
            for line in &report.lines {
                println!("{line}");
            }
            if let Some(round_range) = report.round_range {
                eprintln!("{} traced", render_rounds(round_range));
            }
            match report.divergence {
                Some(divergence) => Err(divergence.to_string()),
                None => Ok(()),
            }
        }
        #[cfg(feature = "agent-eval")]
        Command::AgentEval(command) => {
            let model = spookery_model::http_model::Settings::from_env()
                .and_then(spookery_model::http_model::HttpModel::new)?;
            if let Some(log_path) = &log_path {
                eprintln!("logging to {}", log_path.display());
            }
            run_agent_eval(command, model).await
        }
        Command::New { dir } => {
            create::starter(&dir).map_err(|e| e.to_string())?;
            let dir_text = dir.display();
            print!("Wrote {dir_text}\nspook check {dir_text}\nspook run {dir_text}\nspook play\n");
            Ok(())
        }
    }
}

/// Runs one `spook agent-eval` subcommand on `model` and prints its lines.
#[cfg(feature = "agent-eval")]
async fn run_agent_eval(
    command: AgentEvalCommand,
    model: spookery_model::http_model::HttpModel,
) -> Result<(), String> {
    match command {
        AgentEvalCommand::Run {
            case_dirs,
            out_dir,
            trial_count,
            timeout_secs,
        } => {
            let timeout = std::time::Duration::from_secs(timeout_secs.get());
            let report_trial =
                |case_id: &str, trial_index: u32, outcome: &spookery_agent_eval::trial::Outcome| {
                    println!("{case_id} trial {trial_index}: {}", outcome.as_str());
                };
            spookery_agent_eval::run(
                &case_dirs,
                &out_dir,
                trial_count,
                timeout,
                model,
                report_trial,
            )
            .await
        }
        AgentEvalCommand::Compare {
            a_dir,
            b_dir,
            out_path,
        } => {
            let report_warning = |line: &str| eprintln!("warning: {line}");
            let report =
                spookery_agent_eval::compare::run(&a_dir, &b_dir, &out_path, model, report_warning)
                    .await?;
            print!("{report}");
            Ok(())
        }
    }
}

/// Refuses a `dir` at or under `pack`, an existing `dir` by where its links lead, so a fork
/// never writes into the pack it reads. Returns `Ok` when neither `dir` nor its parent exists.
#[cfg(feature = "host")]
fn refuse_dir_inside_pack(pack: &Path, dir: &Path) -> Result<(), String> {
    let pack_dir = fs::canonicalize(pack).map_err(|err| format!("{}: {err}", pack.display()))?;
    let new_dir = match fs::canonicalize(dir) {
        Ok(existing_dir) => existing_dir,
        Err(_) => {
            let parent = dir.parent().filter(|parent| !parent.as_os_str().is_empty());
            let Ok(parent_dir) = fs::canonicalize(parent.unwrap_or(Path::new("."))) else {
                return Ok(());
            };
            parent_dir.join(dir.file_name().unwrap_or_default())
        }
    };
    if new_dir.starts_with(&pack_dir) {
        return Err(format!("{} is inside {}", dir.display(), pack.display()));
    }
    Ok(())
}

/// Installs the subscriber for `command`. `spook run`, `spook ai-gm`, `spook agent-eval` and
/// `spook play` in its window log to a new file under `logs/`, whose path this returns, and
/// `spook ai-gm` and `spook agent-eval` write their spans beside it. Every other command logs
/// to stderr.
fn init_telemetry(command: &Command) -> Result<(Option<PathBuf>, telemetry::Exporter), String> {
    let (file_prefix, default_directives, writes_spans) = match command {
        #[cfg(feature = "host")]
        Command::Run { .. } => (Some("run"), "warn,spook=info", false),
        #[cfg(feature = "client")]
        Command::AiGm => (Some("ai-gm"), "warn,spook=info", true),
        #[cfg(feature = "agent-eval")]
        Command::AgentEval(_) => (Some("agent-eval"), "warn,spook=info", true),
        #[cfg(feature = "client")]
        Command::Play { raw, plain } if is_window_mode(*raw, *plain) => {
            (Some("play"), "warn", false)
        }
        _ => (None, "warn", false),
    };
    telemetry::init(file_prefix, default_directives, writes_spans)
}

/// Whether `spook play` opens its window: at a terminal, without `--raw` or `--plain`.
#[cfg(feature = "client")]
fn is_window_mode(raw: bool, plain: bool) -> bool {
    !raw && !plain && std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

fn parse_loopback(addr: &str) -> Result<SocketAddr, String> {
    if addr == "127.0.0.1" {
        return Ok(SocketAddr::from(([127, 0, 0, 1], 9737)));
    }
    let port = addr
        .strip_prefix("127.0.0.1:")
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| "NOT_IN_SPEC".to_string())?
        .parse::<u16>()
        .map_err(|_| "NOT_IN_SPEC".to_string())?;
    Ok(SocketAddr::from(([127, 0, 0, 1], port)))
}

#[cfg(feature = "host")]
fn parse_mcp_addr(mcp_addr: Option<String>) -> Result<Option<SocketAddr>, String> {
    mcp_addr.as_deref().map(parse_loopback).transpose()
}
