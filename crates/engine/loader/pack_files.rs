//! A pack's files, from its directory or from memory.

use std::fs;
use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::loader::refusal::{FileText, Locator};
use crate::Reason;

/// Reads one pack's files for a load: from the pack directory, or from files in memory, each
/// as its path from the pack root joined by `/` and its bytes.
pub(super) enum Reader<'f> {
    Dir(&'f Path),
    Memory(&'f [(String, Vec<u8>)]),
}

impl Reader<'_> {
    /// Each `.yaml` file under `dir` in file-name order, as its path and text, or its UTF-8
    /// refusal. An unreadable directory comes first; the files read before it failed still follow.
    pub(super) fn collect_yaml_files(
        &self,
        dir: &str,
    ) -> Vec<Result<(String, String), Vec<Diagnostic>>> {
        let mut files = Vec::new();
        let mut yaml_files = Vec::new();
        if self.collect_yaml_bytes(dir, &mut files).is_err() {
            yaml_files.push(Err(vec![FileText::without_text(dir).refuse_at(
                dir,
                Locator::Nowhere,
                format!("could not read {dir}/"),
                "check that the directory is readable",
            )]));
        }
        for (file, bytes) in files {
            yaml_files.push(match String::from_utf8(bytes) {
                Ok(text) => Ok((file, text)),
                Err(_) => Err(vec![Diagnostic::schema_error(
                    &file,
                    "this file is not UTF-8 text",
                    "save it as UTF-8",
                )
                .at_key_path("schema")]),
            });
        }
        yaml_files
    }

    /// Pushes each `.yaml` file under `dir` onto `out`, in file-name order at each level. No
    /// `dir` pushes nothing, and an unreadable entry is `Reason::Schema`.
    fn collect_yaml_bytes(
        &self,
        dir: &str,
        out: &mut Vec<(String, Vec<u8>)>,
    ) -> Result<(), Reason> {
        match self {
            Self::Dir(root) => collect_entry(&root.join(dir), root, is_yaml, out),
            Self::Memory(files) => {
                let mut files_in_dir: Vec<_> = files
                    .iter()
                    .filter(|(file, _)| is_under(file, dir) && is_yaml(file))
                    .collect();
                files_in_dir.sort_by(|a, b| a.0.split('/').cmp(b.0.split('/')));
                out.extend(files_in_dir.into_iter().cloned());
                Ok(())
            }
        }
    }

    pub(super) fn read_text(&self, file: &str) -> Result<String, Vec<Diagnostic>> {
        if !self.is_file(file) {
            return Err(vec![Diagnostic::error(
                file,
                Reason::NotInSpec,
                &format!("{file} is missing"),
                &format!("add {file}"),
            )
            .at_key_path("schema")]);
        }
        let bytes = match self {
            Self::Dir(root) => fs::read(root.join(file)).ok(),
            Self::Memory(files) => get_bytes(files, file).map(<[u8]>::to_vec),
        };
        let text = bytes.and_then(|bytes| String::from_utf8(bytes).ok());
        text.ok_or_else(|| {
            vec![Diagnostic::error(
                file,
                Reason::Schema,
                "this file could not be read as UTF-8 text",
                "save it as UTF-8",
            )
            .at_key_path("schema")]
        })
    }

    pub(super) fn is_file(&self, file: &str) -> bool {
        match self {
            Self::Dir(root) => root.join(file).is_file(),
            Self::Memory(files) => get_bytes(files, file).is_some(),
        }
    }
}

fn is_under(file: &str, dir: &str) -> bool {
    file.strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn is_yaml(file: &str) -> bool {
    file.ends_with(".yaml")
}

fn get_bytes<'f>(files: &'f [(String, Vec<u8>)], file: &str) -> Option<&'f [u8]> {
    let entry = files.iter().find(|(entry_file, _)| entry_file == file);
    entry.map(|(_, bytes)| bytes.as_slice())
}

/// The files the loader reads: `pack.yaml` and every `.yaml` file under `world/`, `cast/`, `rules/`
/// and `story/`, each as its path from `root` joined by `/` and its bytes, sorted by path. Nothing
/// is parsed, and no other file is opened. An unreadable one is `Reason::Schema`.
pub(crate) fn read_yaml_files(root: &Path) -> Result<Vec<(String, Vec<u8>)>, Reason> {
    let entry_paths = ["pack.yaml", "world", "cast", "rules", "story"];
    read_entries(root, &entry_paths, is_yaml)
}

/// Every file an author ships, in the shape `read_yaml_files` gives: the YAML files, any other file
/// beside them, such as a place's scene, and `assets/`.
pub(crate) fn read_all(root: &Path) -> Result<Vec<(String, Vec<u8>)>, Reason> {
    let entry_paths = ["pack.yaml", "world", "cast", "rules", "story", "assets"];
    read_entries(root, &entry_paths, |_| true)
}

fn read_entries(
    root: &Path,
    entry_paths: &[&str],
    is_wanted: fn(&str) -> bool,
) -> Result<Vec<(String, Vec<u8>)>, Reason> {
    let mut files = Vec::new();
    for entry_path in entry_paths {
        collect_entry(&root.join(entry_path), root, is_wanted, &mut files)?;
    }
    files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Ok(files)
}

/// Pushes `(file, bytes)` onto `out` for the file at `entry_path`, or for each file under it in
/// file-name order at each level, where `file` is the path from `root` joined by `/`. A file for
/// which `is_wanted` is false is never opened. Nothing at `entry_path`, not even a link, pushes
/// nothing. An unreadable entry, such as a link to a missing file, is `Reason::Schema`.
fn collect_entry(
    entry_path: &Path,
    root: &Path,
    is_wanted: fn(&str) -> bool,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Reason> {
    if fs::symlink_metadata(entry_path).is_err() {
        return Ok(());
    }
    if !entry_path.is_dir() {
        let file = entry_path.strip_prefix(root).map_err(|_| Reason::Schema)?;
        let file = file
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        if !is_wanted(&file) {
            return Ok(());
        }
        let bytes = fs::read(entry_path).map_err(|_| Reason::Schema)?;
        out.push((file, bytes));
        return Ok(());
    }
    let mut entries = fs::read_dir(entry_path)
        .map_err(|_| Reason::Schema)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Reason::Schema)?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        collect_entry(&entry.path(), root, is_wanted, out)?;
    }
    Ok(())
}
