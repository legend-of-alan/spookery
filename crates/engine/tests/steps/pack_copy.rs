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

/// Every file under `root`, by its path from `root`, with its bytes, in path order.
pub(crate) fn read_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else if path
                .file_name()
                .is_none_or(|file_name| file_name != ".pack.lock" && file_name != ".pack.rw.lock")
            {
                let relative_path = path.strip_prefix(root).unwrap().to_path_buf();
                out.push((relative_path, fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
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
    assert_eq!(read_files(world.pack()), world.pack_files_before);
}

#[then(expr = "no file outside state\\/ changed")]
fn no_file_outside_state_changed(world: &mut World) {
    let files_now = read_files(world.pack());
    assert_eq!(
        list_files_outside_state(&files_now),
        list_files_outside_state(&world.pack_files_before)
    );
}
