//! A copied docks pack: writing and reading its files, and comparing them with how they stood.

use cucumber::{given, then};

use std::fs;
use std::path::{Path, PathBuf};

use spookery_engine::testing as support;

use crate::World;

/// Write `text` to `file_path`, making its folders first.
pub(crate) fn write_text(file_path: &Path, text: &str) {
    if let Some(parent) = file_path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|err| panic!("mkdir {}: {err}", parent.display()));
    }
    fs::write(file_path, text).unwrap_or_else(|err| panic!("write {}: {err}", file_path.display()));
}

#[given(expr = "a docks session")]
fn a_docks_session(world: &mut World) {
    let pack = support::copy_pack("docks", "crash");
    world.save_before = fs::read_to_string(pack.join("state/save.yaml")).unwrap();
    world.pack = Some(pack);
}

/// The entries of `files` outside `state/`.
fn list_files_outside_state(files: &[(PathBuf, Vec<u8>)]) -> Vec<&(PathBuf, Vec<u8>)> {
    let outside = files.iter().filter(|(path, _)| !path.starts_with("state"));
    outside.collect()
}

#[then(expr = "no pack file changed")]
fn no_pack_file_changed(world: &mut World) {
    assert_eq!(support::read_files(world.pack()), world.pack_files_before);
}

#[then(expr = "no file outside state\\/ changed")]
fn no_file_outside_state_changed(world: &mut World) {
    let files_now = support::read_files(world.pack());
    assert_eq!(
        list_files_outside_state(&files_now),
        list_files_outside_state(&world.pack_files_before)
    );
}
