//! The client's copy of a pack's assets: fetched from the game port once, then kept by hash.

use std::fs;
use std::io::{self, ErrorKind};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use blake2::{Blake2s256, Digest};
use spookery_protocol::AssetBundle;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::ws::CONNECTION_TIMEOUT;

/// The longest response head the client reads.
const HEAD_CAP_BYTES: u64 = 8 * 1024;

/// The path under `cache_dir` of the file `bundle` names. It is fetched from the host at `addr`,
/// within `CONNECTION_TIMEOUT`, unless `cache_dir` holds it already with the bytes its hash says.
pub async fn fetch(
    addr: SocketAddr,
    bundle: &AssetBundle,
    cache_dir: &Path,
) -> io::Result<PathBuf> {
    let is_hash = bundle.hash.len() == 64 && bundle.hash.bytes().all(|b| b.is_ascii_hexdigit());
    if !is_hash {
        return Err(refuse("The host sent an asset hash that is not one."));
    }
    let cached_path = cache_dir.join(&bundle.hash);
    if fs::read(&cached_path).is_ok_and(|content| matches(bundle, &content)) {
        return Ok(cached_path);
    }
    let content = tokio::time::timeout(CONNECTION_TIMEOUT, download(addr, bundle))
        .await
        .map_err(|_| io::Error::new(ErrorKind::TimedOut, "Fetching the assets timed out."))??;
    fs::create_dir_all(cache_dir)?;
    let part_path = cache_dir.join(format!("{}.{}.part", bundle.hash, std::process::id()));
    fs::write(&part_path, content)?;
    fs::rename(&part_path, &cached_path)?;
    Ok(cached_path)
}

/// The bytes the host at `addr` serves for `bundle`, which hash to its hash.
async fn download(addr: SocketAddr, bundle: &AssetBundle) -> io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect(addr).await?;
    let request = format!(
        "GET /assets/{} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n",
        bundle.hash
    );
    stream.write_all(request.as_bytes()).await?;
    let mut response = Vec::new();
    let cap_bytes = bundle.bytes.saturating_add(HEAD_CAP_BYTES);
    stream.take(cap_bytes).read_to_end(&mut response).await?;
    let head_end = (response.windows(4))
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| refuse("The host's answer for the assets has no end to its head."))?;
    let content = response.split_off(head_end + 4);
    if !response.starts_with(b"HTTP/1.1 200 ") || !matches(bundle, &content) {
        return Err(refuse("The host did not send the assets it named."));
    }
    Ok(content)
}

/// Whether `content` is the file `bundle` names.
fn matches(bundle: &AssetBundle, content: &[u8]) -> bool {
    let hash = Blake2s256::digest(content);
    let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    content.len() as u64 == bundle.bytes && hex == bundle.hash
}

fn refuse(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}
