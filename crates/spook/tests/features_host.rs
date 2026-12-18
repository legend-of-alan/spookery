//! Cucumber scenarios for the host, the game port, and the terminal.

#[path = "support.rs"]
#[allow(dead_code)]
mod support;

#[path = "mcp_client.rs"]
#[allow(dead_code)]
mod mcp_client;

#[path = "steps/host.rs"]
#[allow(dead_code)]
mod host;

#[path = "steps/live_session.rs"]
mod live_session;

#[path = "steps/pack_copy.rs"]
mod pack_copy;

#[path = "steps/process.rs"]
mod process;

#[path = "steps/save.rs"]
mod save;

#[path = "steps/ports.rs"]
mod ports;

#[path = "steps/speech.rs"]
mod speech;

#[path = "steps/game_port.rs"]
mod game_port;

#[path = "steps/place.rs"]
mod place;

#[path = "steps/listener_limits.rs"]
mod listener_limits;

#[path = "steps/cli.rs"]
mod cli;

#[path = "steps/digest.rs"]
mod digest;

#[path = "steps/ai_gm.rs"]
mod ai_gm;

#[path = "steps/agent_eval.rs"]
mod agent_eval;

#[path = "steps/ai_gm_loop.rs"]
mod ai_gm_loop;

#[path = "steps/ai_gm_reads.rs"]
mod ai_gm_reads;

#[path = "steps/ai_gm_round.rs"]
mod ai_gm_round;

#[path = "steps/scripted_gm.rs"]
mod scripted_gm;

#[path = "steps/round_output.rs"]
mod round_output;

#[path = "steps/mcp.rs"]
mod mcp;

#[path = "steps/new.rs"]
mod new;

#[path = "steps/gm_terminal.rs"]
mod gm_terminal;

#[path = "steps/refusal.rs"]
mod refusal;

#[path = "steps/one_writer.rs"]
mod one_writer;

#[path = "steps/ws.rs"]
mod ws;

#[path = "steps/claims.rs"]
mod claims;

#[path = "steps/store_failures.rs"]
mod store_failures;

#[path = "steps/recorded_session.rs"]
mod recorded_session;

#[path = "steps/spook_check.rs"]
mod spook_check;

#[path = "steps/verification.rs"]
mod verification;

#[path = "steps/replay.rs"]
mod replay;

#[path = "steps/retention.rs"]
mod retention;

#[path = "steps/travel.rs"]
mod travel;

fn runs(folder: &str) -> bool {
    HOST.contains(&folder)
}

include!("feature_main.rs");
