//! Cucumber scenarios for the world, the rules, and the pack tools.

#[path = "support.rs"]
#[allow(dead_code)]
mod support;

#[path = "mcp_client.rs"]
#[allow(dead_code)]
mod mcp_client;

#[path = "steps/scripted_gm.rs"]
#[allow(dead_code)]
mod scripted_gm;

#[path = "steps/host.rs"]
#[allow(dead_code)]
mod host;

#[path = "steps/live_session.rs"]
mod live_session;

#[path = "steps/pack_copy.rs"]
mod pack_copy;

#[path = "steps/process.rs"]
mod process;

#[path = "steps/cli.rs"]
mod cli;

#[path = "steps/save.rs"]
mod save;

#[path = "steps/replay.rs"]
mod replay;

#[path = "steps/retention.rs"]
mod retention;

#[path = "steps/rules.rs"]
mod rules;

#[path = "steps/verification.rs"]
mod verification;

#[path = "steps/items.rs"]
mod items;

#[path = "steps/rolls.rs"]
mod rolls;

#[path = "steps/expressions.rs"]
mod expressions;

#[path = "steps/spook_check.rs"]
mod spook_check;

#[path = "steps/travel.rs"]
mod travel;

#[path = "steps/lifecycle.rs"]
mod lifecycle;

#[path = "steps/action_triggers.rs"]
mod action_triggers;

#[path = "steps/triggers.rs"]
mod triggers;

#[path = "steps/migrate.rs"]
mod migrate;

#[path = "steps/meters.rs"]
mod meters;

#[path = "steps/stories_and_places.rs"]
mod stories_and_places;

#[path = "steps/modifiers.rs"]
mod modifiers;

#[path = "steps/wake.rs"]
mod wake;

#[path = "steps/fork.rs"]
mod fork;

#[path = "steps/trace.rs"]
mod trace;

fn runs(folder: &str) -> bool {
    !HOST.contains(&folder)
}

include!("feature_main.rs");
