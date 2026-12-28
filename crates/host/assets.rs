//! The pack's assets as one file, and the route on the game port that serves it.

use std::collections::BTreeMap;
use std::{fs, io};

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use spookery_engine::loader::assets::{self, Assets};
use spookery_engine::{compute_blake2s_hex, Session};

use crate::protocol::{AssetBundle, GridView, ASSET_BUNDLE_CAP_BYTES};
use crate::ws::is_loopback;
use crate::Error;

/// The bundle the host serves for as long as it runs, and what a login says of it.
#[derive(Clone)]
pub(super) struct Bundle {
    pub(super) summary: AssetBundle,
    content: Bytes,
}

/// The bundle of the assets of the session's pack as they are now. One over
/// `ASSET_BUNDLE_CAP_BYTES`, which no client would download, is an error.
pub(super) fn build_bundle(session: &Session) -> Result<Bundle, Error> {
    let (root, defs) = (session.root(), session.defs());
    let pack_assets = assets::load(root, defs).map_err(Error::Assets)?;
    let files = (pack_assets.list_files().into_iter())
        .map(|file| Ok((file.to_string(), fs::read(root.join(file))?)))
        .collect::<Result<BTreeMap<_, _>, _>>()
        .map_err(Error::Io)?;
    let content = encode(
        &pack_assets,
        list_grids(session),
        defs.world.max_climb,
        &files,
    );
    if content.len() as u64 > ASSET_BUNDLE_CAP_BYTES {
        let message = format!(
            "The asset bundle is {} bytes, over the {ASSET_BUNDLE_CAP_BYTES} a client downloads.",
            content.len()
        );
        return Err(Error::Io(io::Error::other(message)));
    }
    let hash = compute_blake2s_hex(&content);
    Ok(Bundle {
        summary: AssetBundle {
            url: format!("/assets/{hash}"),
            hash,
            bytes: content.len() as u64,
        },
        content: content.into(),
    })
}

fn list_grids(session: &Session) -> BTreeMap<&str, &GridView> {
    (session.defs().areas.iter())
        .map(|(area_id, area)| (area_id.as_str(), area.grid.view()))
        .collect()
}

/// The start of a bundle: each area's grid, how high an actor may step, and what the files after
/// it are for.
#[derive(Serialize)]
struct Index<'m> {
    #[serde(flatten)]
    pack_assets: &'m Assets,
    /// Each area's grid as its file paints it, by area id.
    grids: BTreeMap<&'m str, &'m GridView>,
    max_climb: u16,
    files: Vec<FileEntry<'m>>,
}

#[derive(Serialize)]
struct FileEntry<'m> {
    file: &'m str,
    bytes: usize,
}

/// A bundle: the length of its index as a big-endian u64, the index as JSON, then the bytes of each
/// of `files`, by path, in the order the index lists them.
fn encode(
    pack_assets: &Assets,
    grids: BTreeMap<&str, &GridView>,
    max_climb: u16,
    files: &BTreeMap<String, Vec<u8>>,
) -> Vec<u8> {
    let entries = (files.iter()).map(|(file, bytes)| FileEntry {
        file,
        bytes: bytes.len(),
    });
    let index = Index {
        pack_assets,
        grids,
        max_climb,
        files: entries.collect(),
    };
    let index_json = serde_json::to_vec(&index).expect("an index always serializes");
    let mut content = (index_json.len() as u64).to_be_bytes().to_vec();
    content.extend(index_json);
    for bytes in files.values() {
        content.extend(bytes);
    }
    content
}

/// `GET /assets/<hash>`: the bundle, to a loopback client that names its hash.
pub(super) fn build_router(bundle: Bundle) -> axum::Router {
    axum::Router::new()
        .route("/assets/{hash}", axum::routing::get(serve_bundle))
        .with_state(bundle)
}

async fn serve_bundle(
    State(bundle): State<Bundle>,
    Path(hash): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !is_loopback(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if bundle.summary.hash != hash {
        return StatusCode::NOT_FOUND.into_response();
    }
    bundle.content.into_response()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #![proptest_config(ProptestConfig {
            cases: 64,
            rng_seed: proptest::test_runner::RngSeed::Fixed(0x1088),
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        #[test]
        fn a_bundle_hash_ignores_the_order_files_are_read_in_and_moves_with_any_byte(
            (files, shuffled) in prop::collection::btree_map(
                "[a-z]{1,8}[.]png",
                prop::collection::vec(any::<u8>(), 1..40),
                1..6,
            )
            .prop_map(|files| files.into_iter().collect::<Vec<_>>())
            .prop_flat_map(|files| (Just(files.clone()), Just(files).prop_shuffle())),
            file_index in any::<prop::sample::Index>(),
            byte_index in any::<prop::sample::Index>(),
            flip in 1u8..,
        ) {
            let hash = |files: Vec<(String, Vec<u8>)>| {
                let files = files.into_iter().collect();
                compute_blake2s_hex(&encode(&Assets::default(), BTreeMap::new(), 1, &files))
            };
            let before = hash(files.clone());
            prop_assert_eq!(&hash(shuffled), &before);
            let mut edited = files;
            let bytes = &mut file_index.get_mut(&mut edited).1;
            *byte_index.get_mut(bytes) ^= flip;
            prop_assert_ne!(hash(edited), before);
        }
    }
}
