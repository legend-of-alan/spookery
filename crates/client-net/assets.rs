//! The client's copy of a pack's assets: fetched from the game port once, then kept by hash.

use std::fs;
use std::io::{self, ErrorKind};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use blake2::{Blake2s256, Digest};
use spookery_protocol::{AssetBundle, ASSET_BUNDLE_CAP_BYTES};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::ws::CONNECTION_TIMEOUT;

/// The longest response head the client reads.
const HEAD_CAP_BYTES: u64 = 8 * 1024;

/// The path under `cache_dir` of the file `bundle` names. It is fetched from the host at `addr`
/// unless `cache_dir` holds it already with the bytes its hash says. A host that sends nothing for
/// `CONNECTION_TIMEOUT` is an error, and so is a bundle over `ASSET_BUNDLE_CAP_BYTES`.
pub async fn fetch(
    addr: SocketAddr,
    bundle: &AssetBundle,
    cache_dir: &Path,
) -> io::Result<PathBuf> {
    let is_hash = bundle.hash.len() == 64
        && (bundle.hash.bytes()).all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if !is_hash {
        return Err(build_invalid_data_error(
            "The host sent an asset hash that is not one.",
        ));
    }
    if bundle.bytes > ASSET_BUNDLE_CAP_BYTES {
        return Err(build_invalid_data_error(
            "The host's assets are too large to fetch.",
        ));
    }
    let cached_path = cache_dir.join(&bundle.hash);
    let (expected_bundle, blocking_path) = (bundle.clone(), cached_path.clone());
    if run_blocking(move || Ok(is_kept(&expected_bundle, &blocking_path))).await? {
        return Ok(cached_path);
    }
    let content = download(addr, bundle).await?;
    let (expected_bundle, blocking_path) = (bundle.clone(), cached_path.clone());
    run_blocking(move || {
        if !matches(&expected_bundle, &content) {
            return Err(build_invalid_data_error(
                "The host did not send the assets it named.",
            ));
        }
        store(&blocking_path, &content)
    })
    .await?;
    Ok(cached_path)
}

/// Runs `work`, which reads, hashes or writes a whole bundle, off the async threads.
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(work).await?
}

/// Whether the file at `cached_path` is the one `bundle` names.
fn is_kept(bundle: &AssetBundle, cached_path: &Path) -> bool {
    fs::metadata(cached_path).is_ok_and(|metadata| metadata.len() == bundle.bytes)
        && fs::read(cached_path).is_ok_and(|content| matches(bundle, &content))
}

/// Writes `content` to `cached_path` whole or not at all, whoever else writes it meanwhile.
fn store(cached_path: &Path, content: &[u8]) -> io::Result<()> {
    static PART_COUNT: AtomicU64 = AtomicU64::new(0);
    if let Some(cache_dir) = cached_path.parent() {
        fs::create_dir_all(cache_dir)?;
    }
    let part_index = PART_COUNT.fetch_add(1, Ordering::Relaxed);
    let part_path = cached_path.with_extension(format!("{}-{part_index}.part", std::process::id()));
    let stored = fs::write(&part_path, content).and_then(|()| fs::rename(&part_path, cached_path));
    if stored.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    stored
}

/// The body the host at `addr` answers a GET of `bundle` with. It reads no more than `bundle.bytes`
/// and `HEAD_CAP_BYTES` together.
async fn download(addr: SocketAddr, bundle: &AssetBundle) -> io::Result<Vec<u8>> {
    let mut stream = timeout(CONNECTION_TIMEOUT, TcpStream::connect(addr)).await??;
    let request = format!(
        "GET /assets/{} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n",
        bundle.hash
    );
    timeout(CONNECTION_TIMEOUT, stream.write_all(request.as_bytes())).await??;
    let mut stream = stream.take(bundle.bytes + HEAD_CAP_BYTES);
    let mut response = Vec::new();
    while timeout(CONNECTION_TIMEOUT, stream.read_buf(&mut response)).await?? > 0 {}
    let head_end = (response.windows(4))
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| {
            build_invalid_data_error("The host's answer for the assets has no end to its head.")
        })?;
    let content = response.split_off(head_end + 4);
    if !response.starts_with(b"HTTP/1.1 200 ") {
        return Err(build_invalid_data_error(
            "The host does not serve the assets it named.",
        ));
    }
    Ok(content)
}

/// Whether `content` is the file `bundle` names.
fn matches(bundle: &AssetBundle, content: &[u8]) -> bool {
    let hash = Blake2s256::digest(content);
    let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    content.len() as u64 == bundle.bytes && hex == bundle.hash
}

fn build_invalid_data_error(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}
