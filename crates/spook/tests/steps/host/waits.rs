use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use spookery_engine::testing::journal::list_round_keys;

use super::{find_live, list_player_waits, read_stdout, PlayerClient};
use crate::support;
use crate::World;

/// Waits until `done` holds for the committed round keys. Each `poll_until`
/// waits for one more round, so a long run only fails when the journal sits
/// still; `want` names the condition in the panic.
pub(crate) async fn wait_rounds_until(
    pack: &Path,
    want: &str,
    done: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let mut seen = 0;
    loop {
        let keys = poll_until(&format!("{want} or a round past {seen}"), async || {
            let keys = list_round_keys(pack);
            if done(&keys) || keys.len() != seen {
                Ok(keys)
            } else {
                Err(seen)
            }
        })
        .await;
        if done(&keys) {
            return keys;
        }
        seen = keys.len();
    }
}

/// Waits until the journal holds at least `count` rounds.
pub(crate) async fn wait_round_count(pack: &Path, count: usize) -> Vec<String> {
    wait_rounds_until(pack, &format!("{count} rounds"), |keys| keys.len() >= count).await
}

/// Waits until a round after `before` holds that actor's player `wait`.
pub(crate) async fn wait_committed_wait(pack: &Path, actor_id: &str, before: usize) -> Vec<String> {
    wait_rounds_until(pack, &format!("{actor_id}'s wait"), |keys| {
        keys.get(before..)
            .unwrap_or_default()
            .iter()
            .any(|key| list_player_waits(pack, key).iter().any(|id| id == actor_id))
    })
    .await
}

/// Waits until a player or the WebSocket GM hears the round that ends at
/// `world_time`, and returns that line.
pub(crate) async fn wait_round(world: &World, world_time: u64) -> String {
    let tag = format!("\"world_time\":{world_time}}}");
    let live = find_live(world);
    let texts: Vec<&Arc<Mutex<String>>> = live
        .players
        .iter()
        .map(PlayerClient::text)
        .chain(live.ws_gm.as_ref().map(|gm| &gm.text))
        .collect();
    poll_until(
        &format!("the round at world_time {world_time}"),
        async || {
            let mut seen = String::new();
            for text in &texts {
                let text = support::read_text(text);
                if let Some(line) = text
                    .lines()
                    .find(|line| line.contains("\"kind\":\"round\"") && line.contains(&tag))
                {
                    return Ok(line.to_string());
                }
                seen.push_str(&text);
            }
            Err(seen)
        },
    )
    .await
}

/// Calls `check` until it returns `Ok`. After `WAIT_LIMIT` it panics with `want` and
/// the last `Err`, which says what was seen instead, printed as is. Between checks
/// the task sleeps, so other scenarios run.
pub(crate) async fn poll_until<T, Seen: std::fmt::Display>(
    want: &str,
    mut check: impl AsyncFnMut() -> Result<T, Seen>,
) -> T {
    let start = Instant::now();
    loop {
        match check().await {
            Ok(done) => return done,
            Err(seen) if start.elapsed() > support::WAIT_LIMIT => panic!("missing {want}\n{seen}"),
            Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
}

pub(crate) async fn wait_until(world: &World, want: &str, done: impl Fn(&str) -> bool) -> String {
    poll_until(want, async || {
        let text = read_stdout(world);
        if done(&text) {
            Ok(text)
        } else {
            Err(text)
        }
    })
    .await
}

pub(crate) async fn wait_suffix(slot: &Arc<Mutex<String>>, offset: usize, needle: &str) -> String {
    poll_until(needle, async || {
        let text = support::read_text(slot);
        let added = text.get(offset..).unwrap_or("").to_string();
        if added.contains(needle) {
            Ok(added)
        } else {
            Err(added)
        }
    })
    .await
}
