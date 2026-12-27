//! A pack's assets as the game port serves them and as play caches them.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::SystemTime;

use cucumber::{given, then, when};
use serde_json::Value;
use spookery_engine::compute_blake2s_hex;

use super::host::{self, wait};
use crate::support;
use crate::World;

/// The `asset_bundle` of the login the last connection got.
fn read_asset_bundle(world: &World) -> Value {
    let login = world.last_reply.lines().next().unwrap_or_default();
    let login: Value = serde_json::from_str(login).unwrap_or_else(|err| panic!("{err}: {login}"));
    login["payload"]["asset_bundle"].clone()
}

/// The status and body of `GET <url>` on the game port, asked for as host `host_name`, or as the
/// address itself.
async fn send_get(world: &World, url: &str, host_name: Option<&str>) -> (u16, Vec<u8>) {
    let addr = host::read_game_addr(world);
    let host_name = host_name.unwrap_or(&addr);
    let request = format!("GET {url} HTTP/1.1\r\nHost: {host_name}\r\nConnection: close\r\n\r\n");
    let mut response = support::run_blocking(move || {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        response
    })
    .await;
    let head_end = (response.windows(4))
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    let body = response.split_off(head_end + 4);
    let head = String::from_utf8(response).unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body)
}

/// Where the client caches its assets.
fn build_cache_dir(world: &World) -> PathBuf {
    let cache_dir = world.play_cache_dir.as_ref().unwrap();
    cache_dir.join("spookery/assets")
}

/// The one bundle the client has cached, or what is cached instead.
fn find_cached_bundle(world: &World) -> Result<PathBuf, String> {
    let cache_dir = build_cache_dir(world);
    let files =
        fs::read_dir(&cache_dir).map_err(|err| format!("{}: {err}", cache_dir.display()))?;
    let mut paths: Vec<PathBuf> = files.map(|entry| entry.unwrap().path()).collect();
    match paths.len() {
        1 => Ok(paths.remove(0)),
        _ => Err(format!("{paths:?}")),
    }
}

#[then(
    expr = "a GET of the login's asset bundle returns exactly its bytes, which hash to its hash"
)]
async fn a_get_returns_the_bundle(world: &mut World) {
    let bundle = read_asset_bundle(world);
    let (status, body) = send_get(world, bundle["url"].as_str().unwrap(), None).await;
    assert_eq!(status, 200);
    assert_eq!(Some(body.len() as u64), bundle["bytes"].as_u64());
    assert_eq!(compute_blake2s_hex(&body), bundle["hash"].as_str().unwrap());
    for file in [
        "world/areas/docks_shop.glb",
        "assets/actors/rowan.png",
        "assets/actors/rowan_portrait.png",
        "assets/equipment/latch.png",
    ] {
        let asset = fs::read(host::find_pack(world).join(file)).unwrap();
        assert!(
            body.windows(asset.len()).any(|window| window == asset),
            "{file}"
        );
    }
}

#[then(
    expr = "the asset bundle has a {int} by {int} grid for {string} with {int} painted rects, and a max_climb of {int}"
)]
async fn the_bundle_has_the_grid(
    world: &mut World,
    width: u16,
    height: u16,
    area_id: String,
    rect_count: usize,
    max_climb: u16,
) {
    let bundle = read_asset_bundle(world);
    let (_, body) = send_get(world, bundle["url"].as_str().unwrap(), None).await;
    let (index_length, rest) = body.split_at(8);
    let index_length = u64::from_be_bytes(index_length.try_into().unwrap()) as usize;
    let index: Value = serde_json::from_slice(&rest[..index_length]).unwrap();
    let grid = &index["grids"][&area_id];
    assert_eq!(grid["size"], serde_json::json!([width, height]), "{index}");
    assert_eq!(
        grid["tiles"].as_array().unwrap().len(),
        rect_count,
        "{grid}"
    );
    assert_eq!(index["max_climb"], max_climb, "{index}");
}

#[then(expr = "a GET of another hash is answered with {int}")]
async fn a_get_of_another_hash(world: &mut World, status: u16) {
    let url = format!("/assets/{}", "0".repeat(64));
    assert_eq!(send_get(world, &url, None).await.0, status);
}

#[then(expr = "a GET of the login's asset bundle for the host {string} is answered with {int}")]
async fn a_get_for_another_host(world: &mut World, host_name: String, status: u16) {
    let bundle = read_asset_bundle(world);
    let url = bundle["url"].as_str().unwrap();
    assert_eq!(send_get(world, url, Some(&host_name)).await.0, status);
}

#[given(expr = "a client that has cached no assets")]
fn a_client_that_has_cached_nothing(world: &mut World) {
    world.play_cache_dir = Some(support::create_fresh_dir("play-cache"));
}

#[when(expr = "the client caches the assets the login names")]
async fn the_client_caches_what_the_login_names(world: &mut World) {
    let addr = host::read_game_addr(world).parse().unwrap();
    let bundle = serde_json::from_value(read_asset_bundle(world)).unwrap();
    spookery_client_net::assets::ensure_cached(addr, &bundle, &build_cache_dir(world))
        .await
        .unwrap();
}

#[then(expr = "the client has cached the pack's assets")]
async fn the_client_has_cached_the_bundle(world: &mut World) {
    wait::until("the cached assets", async || {
        let cached_path = find_cached_bundle(world)?;
        let content = fs::read(&cached_path).map_err(|err| err.to_string())?;
        let hash = compute_blake2s_hex(&content);
        if cached_path
            .file_name()
            .is_some_and(|name| name == hash.as_str())
        {
            Ok(())
        } else {
            Err(format!("{} holds {hash}", cached_path.display()))
        }
    })
    .await;
}

#[when(expr = "the cached assets are dated 1970")]
fn the_cached_assets_are_dated_1970(world: &mut World) {
    let file = fs::File::options()
        .write(true)
        .open(find_cached_bundle(world).unwrap())
        .unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
}

#[then(expr = "the cached assets are still dated 1970")]
fn the_cached_assets_are_still_dated_1970(world: &mut World) {
    let metadata = fs::metadata(find_cached_bundle(world).unwrap()).unwrap();
    assert_eq!(metadata.modified().unwrap(), SystemTime::UNIX_EPOCH);
}

#[when(expr = "the cached assets are damaged")]
fn the_cached_assets_are_damaged(world: &mut World) {
    let cached_path = find_cached_bundle(world).unwrap();
    let mut content = fs::read(&cached_path).unwrap();
    *content.last_mut().unwrap() ^= 1;
    fs::write(cached_path, content).unwrap();
}
