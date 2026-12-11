use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

pub(crate) use spookery_engine::testing::*;
use spookery_engine::{component, ecs, entity, Meter, Save};

/// Change `actor_id`'s meter `meter_id` as `edit` says, through the writer.
pub(crate) fn edit_meter(
    defs: &PackDefs,
    now: &mut ecs::Writer<'_, Save>,
    actor_id: &str,
    meter_id: &str,
    edit: impl FnOnce(&mut Meter),
) {
    let entity_id = entity::Id::Actor(actor_id.into());
    let meter = read_meter(defs, now, &entity_id, meter_id);
    let mut meter = meter.unwrap_or_else(|err| panic!("{actor_id} has no {meter_id}: {err}"));
    edit(&mut meter);
    (now.get_mut::<Meter>(&entity_id))
        .set(meter_id, Some(meter))
        .unwrap();
}

/// A fresh path under the temp dir that nothing holds yet.
pub(crate) fn build_fresh_path(label: &str) -> std::path::PathBuf {
    let dir = create_fresh_dir(label);
    std::fs::remove_dir(&dir).unwrap();
    dir
}

/// Set `key` in `pack`'s `pack.yaml` to `rounds`, and match the save to the pack.
pub(crate) fn set_pack_rounds(pack: &Path, key: &str, rounds: u64) {
    add_pack_key(pack, key, rounds);
    match_save_to_pack(pack);
}

/// Add `key: rounds` to the end of `pack`'s `pack.yaml`, and leave the save as it is.
pub(crate) fn add_pack_key(pack: &Path, key: &str, rounds: u64) {
    let path = pack.join("pack.yaml");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read pack.yaml: {err}"));
    let next = format!("{}\n{key}: {rounds}\n", text.trim_end());
    std::fs::write(&path, next).unwrap_or_else(|err| panic!("write pack.yaml: {err}"));
}

/// Set `key` to `value` in the `time:` block of `pack`'s `world/world.yaml`, adding the block
/// when there is none, and leave the save as it is.
pub(crate) fn add_time_key(pack: &Path, key: &str, value: &str) {
    let path = pack.join("world/world.yaml");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read world: {err}"));
    let line = format!("  {key}: {value}\n");
    let next = if text.contains("\ntime:\n") {
        text.replacen("\ntime:\n", &format!("\ntime:\n{line}"), 1)
    } else {
        text.replacen(
            "schema: world\n",
            &format!("schema: world\ntime:\n{line}"),
            1,
        )
    };
    assert_ne!(next, text, "world.yaml has no schema line");
    std::fs::write(&path, next).unwrap_or_else(|err| panic!("write world: {err}"));
}

/// Before round 1, match the pack's save to its files, because a migrate would discard the
/// steps' edits. After it, migrate.
pub(crate) fn match_or_migrate_save(pack: &Path) {
    if spookery_engine::testing::journal::list_round_keys(pack).is_empty() {
        match_save_to_pack(pack);
    } else {
        spookery_engine::migrate_pack(pack).unwrap_or_else(|err| panic!("migrate: {err}"));
    }
}

/// Give `entity_id` meter `meter_id` at `base`, with no offset, through the writer.
pub(crate) fn put_meter(
    now: &mut ecs::Writer<'_, Save>,
    entity_id: &entity::Id,
    meter_id: &str,
    base: i64,
) {
    let meter = Some(Meter { base, offset: 0 });
    now.get_mut::<Meter>(entity_id)
        .set(meter_id, meter)
        .unwrap();
}

/// The save at `pack`'s journal tip, as its file holds it.
pub(crate) fn read_save_json(pack: &Path) -> serde_json::Value {
    serde_json::to_value(&*replay_world(pack)).unwrap_or_else(|err| panic!("save: {err}"))
}

/// Leave `entity_id`, an actor or a place, holding `count` of `item_id`, through the writer.
pub(crate) fn put_items(
    now: &mut ecs::Writer<'_, Save>,
    entity_id: &entity::Id,
    item_id: &str,
    count: u32,
) {
    let current = now
        .reader()
        .get::<component::Item>(entity_id)
        .get(item_id)
        .copied();
    let delta = i64::from(count) - i64::from(current.unwrap_or(0));
    (now.get_mut::<component::Item>(entity_id))
        .shift(item_id, delta, None)
        .unwrap();
}

/// How long any test waits for an event before it fails.
pub(crate) const WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Awaits `work`, and panics naming `what` if it takes longer than `WAIT_LIMIT`.
pub(crate) async fn expect_within_limit<T>(
    what: impl std::fmt::Display,
    work: impl std::future::Future<Output = T>,
) -> T {
    tokio::time::timeout(WAIT_LIMIT, work)
        .await
        .unwrap_or_else(|_| panic!("timed out: {what}"))
}

/// Runs blocking `work` on tokio's blocking pool, so other scenarios run meanwhile. A panic in
/// `work` panics here.
pub(crate) async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|err| std::panic::resume_unwind(err.into_panic()))
}

/// Runs spook with `args` until it exits. Its stdin is empty, so it never waits on the test
/// runner's.
pub(crate) async fn run_spook(args: &[&str]) -> (ExitStatus, String, String) {
    spawn(args).wait_with_output().await
}

#[derive(Debug)]
pub(crate) struct Process {
    pub command_line: String,
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub stdout: Arc<Mutex<String>>,
    pub stderr: Arc<Mutex<String>>,
    /// The threads that copy stdout and stderr into their buffers.
    pub drains: Vec<JoinHandle<()>>,
}

impl Process {
    /// Closes stdin, waits for both pipes to reach EOF and the child to exit, then returns its
    /// status, stdout and stderr. Panics with the output so far after `WAIT_LIMIT`.
    pub(crate) async fn wait_with_output(&mut self) -> (ExitStatus, String, String) {
        self.stdin = None;
        let drains = std::mem::take(&mut self.drains);
        let join_drains = run_blocking(move || {
            for drain in drains {
                drain
                    .join()
                    .unwrap_or_else(|_| panic!("a drain thread panicked"));
            }
        });
        expect_within_limit(&*self, join_drains).await;
        let status = self
            .child
            .wait()
            .unwrap_or_else(|err| panic!("wait: {err}"));
        (status, read_text(&self.stdout), read_text(&self.stderr))
    }
}

impl std::fmt::Display for Process {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (stdout, stderr) = (read_text(&self.stdout), read_text(&self.stderr));
        let command_line = &self.command_line;
        write!(f, "{command_line}\nstdout:\n{stdout}\nstderr:\n{stderr}")
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn spawn(args: &[&str]) -> Process {
    let mut command = Command::new(env!("CARGO_BIN_EXE_spook"));
    command.args(args);
    command
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .unwrap_or_else(|err| panic!("spawn spook: {err}"));
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let stdout_buf = Arc::new(Mutex::new(String::new()));
    let stderr_buf = Arc::new(Mutex::new(String::new()));
    let drains = vec![
        drain(stdout, Arc::clone(&stdout_buf)),
        drain(stderr, Arc::clone(&stderr_buf)),
    ];
    Process {
        command_line: format!("spook {}", args.join(" ")),
        child,
        stdin,
        stdout: stdout_buf,
        stderr: stderr_buf,
        drains,
    }
}

/// Copies everything `reader` yields into `slot` on its own thread, until EOF.
pub(crate) fn drain(
    reader: impl Read + Send + 'static,
    slot: Arc<Mutex<String>>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut buf = [0u8; 256];
        let mut pending = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    let complete_len = match std::str::from_utf8(&pending) {
                        Err(err) if err.error_len().is_none() => err.valid_up_to(),
                        _ => pending.len(),
                    };
                    let mut text = slot.lock().unwrap_or_else(|err| err.into_inner());
                    text.push_str(&String::from_utf8_lossy(&pending[..complete_len]));
                    pending.drain(..complete_len);
                }
            }
        }
        let mut text = slot.lock().unwrap_or_else(|err| err.into_inner());
        text.push_str(&String::from_utf8_lossy(&pending));
    })
}

pub(crate) fn read_text(slot: &Arc<Mutex<String>>) -> String {
    slot.lock().unwrap().clone()
}

/// Split the two-way line `a <-> b` in the pack's map, which has no fields, into `a -> b` and
/// `b -> a`, each followed by its own `fields`, indented YAML lines or `""`.
pub(crate) fn split_path(pack: &Path, [a, b]: [&str; 2], [a_fields, b_fields]: [&str; 2]) {
    let path = pack.join("world/map.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    let line = format!("  - path: {a} <-> {b}\n");
    assert!(text.contains(&line), "no {line} in the map");
    let split = format!("  - path: {a} -> {b}\n{a_fields}  - path: {b} -> {a}\n{b_fields}");
    std::fs::write(&path, text.replacen(&line, &split, 1)).unwrap();
}

/// Insert `block`, whole top-level keys such as `rules:`, at the end of the frontmatter of the
/// Markdown file at `path`.
pub(crate) fn insert_before_fence(path: &Path, block: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    let index = text
        .find("\n---\n")
        .unwrap_or_else(|| panic!("no fence in {}", path.display()));
    let mut next = text[..index].to_string();
    if !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str(block);
    if !block.ends_with('\n') {
        next.push('\n');
    }
    next.push_str(&text[index + 1..]);
    std::fs::write(path, next).unwrap();
}

pub(crate) fn build_pack_arg(pack: &Path) -> String {
    pack.to_str()
        .unwrap_or_else(|| panic!("pack path is not utf-8"))
        .to_string()
}
