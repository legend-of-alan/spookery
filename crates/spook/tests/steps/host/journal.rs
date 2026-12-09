use std::path::Path;

use serde_json::Value;
use spookery_engine::testing::journal::list_round_keys;

use super::deadline;

/// Waits until `done` holds for the committed round keys. Each `deadline::wait_until`
/// waits for one more round, so a long run only fails when the journal sits
/// still; `want` names the condition in the panic.
pub(crate) async fn wait_rounds_until(
    pack: &Path,
    want: &str,
    done: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let mut seen = 0;
    loop {
        let keys = deadline::wait_until(&format!("{want} or a round past {seen}"), async || {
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

/// The actors whose player `wait` is in that round.
pub(crate) fn list_player_waits(pack: &Path, key: &str) -> Vec<String> {
    let text = spookery_engine::testing::journal::read_line_text(pack, key)
        .unwrap_or_else(|err| panic!("read {key}: {}", err.detail));
    let line: Value =
        serde_json::from_str(text.trim_end()).unwrap_or_else(|err| panic!("{key}: {err}"));
    let rounds = line["rounds"]
        .as_array()
        .unwrap_or_else(|| panic!("rounds"));
    rounds.last().unwrap_or_else(|| panic!("no round"))["intents"]
        .as_array()
        .unwrap_or_else(|| panic!("intents"))
        .iter()
        .filter(|intent| intent["verb"] == "wait" && intent["source"] == "player")
        .map(|intent| {
            intent["actor"]
                .as_str()
                .unwrap_or_else(|| panic!("actor"))
                .to_string()
        })
        .collect()
}
