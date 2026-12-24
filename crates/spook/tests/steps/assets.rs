//! A pack's assets as the game port serves them and as play keeps them.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::SystemTime;

use cucumber::{given, then, when};
use serde_json::Value;
use spookery_engine::compute_blake2s_hex;

use super::host::{self, wait};
use super::pack_copy::replace_in_file;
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

/// Where the client keeps its assets.
fn build_kept_dir(world: &World) -> PathBuf {
    let cache_dir = world.play_cache_dir.as_ref().unwrap();
    cache_dir.join("spookery/assets")
}

/// The one file the client keeps, or what it keeps instead.
fn find_kept_file(world: &World) -> Result<PathBuf, String> {
    let kept_dir = build_kept_dir(world);
    let files = fs::read_dir(&kept_dir).map_err(|err| format!("{}: {err}", kept_dir.display()))?;
    let mut paths: Vec<PathBuf> = files.map(|entry| entry.unwrap().path()).collect();
    match paths.len() {
        1 => Ok(paths.remove(0)),
        _ => Err(format!("{paths:?}")),
    }
}

#[given(expr = "a docks session without assets")]
fn a_docks_session_that_declares_none(world: &mut World) {
    let pack = support::copy_pack("docks", "no-assets");
    fs::remove_dir_all(pack.join("assets")).unwrap();
    let place_path = pack.join("world/places/docks_shop.yaml");
    replace_in_file(&place_path, "scene: docks_shop.glb\n", "");
    support::match_save_to_pack(&pack);
    world.pack = Some(pack);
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
        "world/places/docks_shop.glb",
        "assets/actors/rowan.png",
        "assets/actors/rowan_portrait.png",
        "assets/gear/latch.png",
    ] {
        let asset = fs::read(host::find_pack(world).join(file)).unwrap();
        assert!(
            body.windows(asset.len()).any(|window| window == asset),
            "{file}"
        );
    }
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

#[then(expr = "the login names no asset bundle")]
fn the_login_names_no_asset_bundle(world: &mut World) {
    assert_eq!(
        read_asset_bundle(world),
        Value::Null,
        "{}",
        world.last_reply
    );
}

#[given(expr = "a client that has kept no assets")]
fn a_client_that_has_kept_nothing(world: &mut World) {
    world.play_cache_dir = Some(support::create_fresh_dir("play-cache"));
}

#[when(expr = "the client fetches the assets the login names")]
async fn the_client_fetches_what_the_login_names(world: &mut World) {
    let addr = host::read_game_addr(world).parse().unwrap();
    let bundle = serde_json::from_value(read_asset_bundle(world)).unwrap();
    spookery_client_net::assets::fetch(addr, &bundle, &build_kept_dir(world))
        .await
        .unwrap();
}

#[then(expr = "the client has kept the pack's assets")]
async fn the_client_has_kept_the_bundle(world: &mut World) {
    wait::until("the kept assets", async || {
        let kept_path = find_kept_file(world)?;
        let content = fs::read(&kept_path).map_err(|err| err.to_string())?;
        let hash = compute_blake2s_hex(&content);
        if kept_path
            .file_name()
            .is_some_and(|name| name == hash.as_str())
        {
            Ok(())
        } else {
            Err(format!("{} holds {hash}", kept_path.display()))
        }
    })
    .await;
}

#[when(expr = "the kept assets are dated 1970")]
fn the_kept_assets_are_dated_1970(world: &mut World) {
    let file = fs::File::options()
        .write(true)
        .open(find_kept_file(world).unwrap())
        .unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
}

#[then(expr = "the kept assets are still dated 1970")]
fn the_kept_assets_are_still_dated_1970(world: &mut World) {
    let metadata = fs::metadata(find_kept_file(world).unwrap()).unwrap();
    assert_eq!(metadata.modified().unwrap(), SystemTime::UNIX_EPOCH);
}

#[when(expr = "the kept assets are damaged")]
fn the_kept_assets_are_damaged(world: &mut World) {
    let kept_path = find_kept_file(world).unwrap();
    let mut content = fs::read(&kept_path).unwrap();
    *content.last_mut().unwrap() ^= 1;
    fs::write(kept_path, content).unwrap();
}
