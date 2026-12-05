use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::support;

/// Calls `check` until it returns `Ok`. After `WAIT_LIMIT` it panics with `want` and
/// the last `Err`, which says what was seen instead, printed as is. Between checks
/// the task sleeps.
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

pub(crate) fn push_line(slot: &Arc<Mutex<String>>, line: &str) {
    let mut text = slot.lock().unwrap_or_else(|err| err.into_inner());
    text.push_str(line);
    if !line.ends_with('\n') {
        text.push('\n');
    }
}
