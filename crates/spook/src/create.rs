//! Create a pack directory: the starter pack `spook new` writes, or the files of a fork.

use std::fs;
use std::io;
use std::path::Path;

/// Files of the starter pack, in write order.
const FILES: &[(&str, &[u8])] = &[
    (
        "pack.yaml",
        include_bytes!("../templates/starter/pack.yaml"),
    ),
    (
        "world/places/yard.yaml",
        include_bytes!("../templates/starter/world/places/yard.yaml"),
    ),
    (
        "world/places/yard.glb",
        include_bytes!("../templates/starter/world/places/yard.glb"),
    ),
    (
        "world/places/lane.yaml",
        include_bytes!("../templates/starter/world/places/lane.yaml"),
    ),
    (
        "world/places/lane.glb",
        include_bytes!("../templates/starter/world/places/lane.glb"),
    ),
    (
        "world/map.yaml",
        include_bytes!("../templates/starter/world/map.yaml"),
    ),
    (
        "cast/keeper.yaml",
        include_bytes!("../templates/starter/cast/keeper.yaml"),
    ),
    (
        "cast/pc-ada.yaml",
        include_bytes!("../templates/starter/cast/pc-ada.yaml"),
    ),
    (
        "rules/verbs.yaml",
        include_bytes!("../templates/starter/rules/verbs.yaml"),
    ),
    (
        "rules/meters.yaml",
        include_bytes!("../templates/starter/rules/meters.yaml"),
    ),
    (
        "assets/manifest.yaml",
        include_bytes!("../templates/starter/assets/manifest.yaml"),
    ),
    (
        "assets/actors/ada.png",
        include_bytes!("../templates/starter/assets/actors/ada.png"),
    ),
    (
        "assets/actors/keeper.png",
        include_bytes!("../templates/starter/assets/actors/keeper.png"),
    ),
    (
        "state/save.yaml",
        include_bytes!("../templates/starter/state/save.yaml"),
    ),
];

pub(crate) enum Error {
    Message(String),
    Io(io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Message(text) => f.write_str(text),
            Error::Io(err) => write!(f, "{err}"),
        }
    }
}

/// Create the starter pack in `dir`, as `pack` does.
pub(crate) fn starter(dir: &Path) -> Result<(), Error> {
    pack(dir, FILES)
}

/// Create a pack in `dir` from `files`, each a path from `dir` joined by `/` and its bytes.
/// An existing non-empty directory is refused and left untouched.
/// A missing parent is refused and left uncreated.
/// A failed write removes whatever this call created.
pub(crate) fn pack(dir: &Path, files: &[(impl AsRef<str>, impl AsRef<[u8]>)]) -> Result<(), Error> {
    let created = if dir.exists() {
        if !dir.is_dir() {
            return Err(Error::Message(format!(
                "{} is not a directory",
                dir.display()
            )));
        }
        if !is_empty(dir)? {
            return Err(Error::Message(format!("{} is not empty", dir.display())));
        }
        false
    } else {
        if let Some(parent) = dir.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                return Err(Error::Message(format!(
                    "{} does not exist",
                    parent.display()
                )));
            }
        }
        fs::create_dir(dir).map_err(Error::Io)?;
        true
    };

    if let Err(err) = write_files(dir, files) {
        undo_write(dir, files, created);
        return Err(err);
    }
    Ok(())
}

fn is_empty(dir: &Path) -> Result<bool, Error> {
    let mut entries = fs::read_dir(dir).map_err(Error::Io)?;
    Ok(entries.next().is_none())
}

#[cfg(test)]
thread_local! {
    static STOP_BEFORE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

fn stop_for_test(index: usize) -> Result<(), Error> {
    #[cfg(test)]
    if STOP_BEFORE.with(|cell| cell.get() == Some(index)) {
        return Err(Error::Message("the pack write stopped".to_string()));
    }
    #[cfg(not(test))]
    let _ = index;
    Ok(())
}

fn write_files(dir: &Path, files: &[(impl AsRef<str>, impl AsRef<[u8]>)]) -> Result<(), Error> {
    for (index, (relative_path, bytes)) in files.iter().enumerate() {
        stop_for_test(index)?;
        let file_path = dir.join(relative_path.as_ref());
        if let Some(parent) = file_path.parent() {
            fs::create_dir_all(parent).map_err(Error::Io)?;
        }
        fs::write(&file_path, bytes.as_ref()).map_err(Error::Io)?;
    }
    Ok(())
}

fn undo_write(dir: &Path, files: &[(impl AsRef<str>, impl AsRef<[u8]>)], created: bool) {
    if created {
        let _ = fs::remove_dir_all(dir);
        return;
    }
    for (relative_path, _) in files.iter().rev() {
        let _ = fs::remove_file(dir.join(relative_path.as_ref()));
    }
    let mut dirs = list_parent_dirs(files);
    dirs.sort_by_key(|relative_dir| std::cmp::Reverse(relative_dir.components().count()));
    for relative_dir in dirs {
        let _ = fs::remove_dir(dir.join(relative_dir));
    }
}

fn list_parent_dirs(files: &[(impl AsRef<str>, impl AsRef<[u8]>)]) -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    for (relative_path, _) in files {
        let mut relative_dir = Path::new(relative_path.as_ref());
        while let Some(parent) = relative_dir.parent() {
            if parent.as_os_str().is_empty() {
                break;
            }
            if !dirs.iter().any(|have| have == parent) {
                dirs.push(parent.to_path_buf());
            }
            relative_dir = parent;
        }
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use spookery_engine::testing::create_fresh_dir;

    struct StopBefore;

    impl StopBefore {
        fn arm(index: usize) -> Self {
            STOP_BEFORE.with(|cell| cell.set(Some(index)));
            Self
        }
    }

    impl Drop for StopBefore {
        fn drop(&mut self) {
            STOP_BEFORE.with(|cell| cell.set(None));
        }
    }

    fn expect_starter_error(dir: &Path) -> String {
        match starter(dir) {
            Ok(()) => panic!("created the starter pack"),
            Err(err) => err.to_string(),
        }
    }

    #[test]
    fn a_failed_write_leaves_an_existing_directory_empty() {
        let dir = create_fresh_dir("new-fail");
        let stop = StopBefore::arm(2);
        let err = expect_starter_error(&dir);
        drop(stop);
        assert_eq!(err, "the pack write stopped");
        assert!(
            fs::read_dir(&dir).unwrap().next().is_none(),
            "directory was not emptied"
        );
        if let Err(err) = starter(&dir) {
            panic!("{err}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_removes_a_directory_it_created() {
        let root = create_fresh_dir("new-gone");
        let dir = root.join("pack");
        let stop = StopBefore::arm(2);
        let err = expect_starter_error(&dir);
        drop(stop);
        assert_eq!(err, "the pack write stopped");
        assert!(!dir.exists(), "{}", dir.display());
        let _ = fs::remove_dir_all(&root);
    }
}
