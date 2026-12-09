use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::support;

/// Calls `check` until it returns `Ok`. After `WAIT_LIMIT` it panics with `label` and
/// the last `Err`, which says what was seen instead, printed as is. Between checks
/// the task sleeps.
pub(crate) async fn until<T, Seen: std::fmt::Display>(
    label: &str,
    mut check: impl AsyncFnMut() -> Result<T, Seen>,
) -> T {
    let start = Instant::now();
    loop {
        match check().await {
            Ok(done) => return done,
            Err(seen) if start.elapsed() > support::WAIT_LIMIT => panic!("missing {label}\n{seen}"),
            Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
}

pub(crate) async fn text_after(slot: &Arc<Mutex<String>>, offset: usize, pattern: &str) -> String {
    until(pattern, async || {
        let text = support::read_text(slot);
        let added = text.get(offset..).unwrap_or("").to_string();
        if added.contains(pattern) {
            Ok(added)
        } else {
            Err(added)
        }
    })
    .await
}
