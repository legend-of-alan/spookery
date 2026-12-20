//! A pack's files as text, from its directory or from memory, and each Markdown page split at its
//! frontmatter.

use std::fs;
use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::loader::refusal::{FileText, Locator};
use crate::Reason;

/// A Markdown file split at its frontmatter fence. `text` is the whole file, and
/// `frontmatter` starts at the opening fence, so its line numbers are the file's.
pub(super) struct Page {
    pub file: String,
    pub text: String,
    pub frontmatter: String,
    pub body: String,
}

/// Reads one pack's files for a load: from the pack directory, or from files in memory, each
/// as its path from the pack root joined by `/` and its bytes.
pub(super) enum Reader<'f> {
    Dir(&'f Path),
    Memory(&'f [(String, Vec<u8>)]),
}

impl Reader<'_> {
    /// Each `.md` file under `dir` in file-name order, split at its frontmatter, or its UTF-8
    /// or frontmatter refusal. An unreadable directory comes first; the files read before it
    /// failed still follow.
    pub(super) fn collect_markdown(&self, dir: &str) -> Vec<Result<Page, Vec<Diagnostic>>> {
        let mut files = Vec::new();
        let mut pages = Vec::new();
        if self.collect_files(dir, &mut files).is_err() {
            pages.push(Err(vec![refuse_unreadable_dir(dir)]));
        }
        for (file, bytes) in files {
            if !file.ends_with(".md") {
                continue;
            }
            let Ok(text) = String::from_utf8(bytes) else {
                pages.push(Err(vec![Diagnostic::schema_error(
                    &file,
                    "this file is not UTF-8 text",
                    "save it as UTF-8",
                )
                .at_key_path("schema")]));
                continue;
            };
            let split = split_frontmatter(&file, &text)
                .map(|(frontmatter, body)| (frontmatter.to_string(), body.to_string()));
            pages.push(split.map(|(frontmatter, body)| Page {
                file,
                text,
                frontmatter,
                body,
            }));
        }
        pages
    }

    /// Pushes each file under the top-level `dir` onto `out`, in file-name order at each level. No
    /// `dir` pushes nothing, and an unreadable entry is `Reason::Schema`.
    pub(super) fn collect_files(
        &self,
        dir: &str,
        out: &mut Vec<(String, Vec<u8>)>,
    ) -> Result<(), Reason> {
        match self {
            Self::Dir(root) => collect_entry(&root.join(dir), root, out),
            Self::Memory(files) => {
                let mut files_in_dir: Vec<_> = files
                    .iter()
                    .filter(|(file, _)| is_under(file, dir))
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

    pub(super) fn is_dir(&self, dir: &str) -> bool {
        match self {
            Self::Dir(root) => root.join(dir).is_dir(),
            Self::Memory(files) => files.iter().any(|(file, _)| is_under(file, dir)),
        }
    }
}

/// Whether `file` is under the top-level `dir`.
fn is_under(file: &str, dir: &str) -> bool {
    file.split_once('/').is_some_and(|(first, _)| first == dir)
}

fn get_bytes<'f>(files: &'f [(String, Vec<u8>)], file: &str) -> Option<&'f [u8]> {
    let entry = files.iter().find(|(entry_file, _)| entry_file == file);
    entry.map(|(_, bytes)| bytes.as_slice())
}

pub(super) fn refuse_unreadable_dir(dir: &str) -> Diagnostic {
    FileText::without_text(dir).refuse_at(
        dir,
        Locator::Nowhere,
        format!("could not read {dir}/"),
        "check that the directory is readable",
    )
}

/// `pack.yaml` and every file under `world/`, `cast/`, `rules/` and `story/`, each as its path
/// from `root` joined by `/` and its bytes, sorted by path. Nothing is parsed. An unreadable file
/// is `Reason::Schema`.
pub(crate) fn read_all(root: &Path) -> Result<Vec<(String, Vec<u8>)>, Reason> {
    let mut files = Vec::new();
    for entry_path in ["pack.yaml", "world", "cast", "rules", "story"] {
        collect_entry(&root.join(entry_path), root, &mut files)?;
    }
    files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Ok(files)
}

/// Pushes `(file, bytes)` onto `out` for the file at `entry_path`, or for each file under it in
/// file-name order at each level, where `file` is the path from `root` joined by `/`. Nothing at
/// `entry_path`, not even a link, pushes nothing. An unreadable entry, such as a link to a missing
/// file, is `Reason::Schema`.
fn collect_entry(
    entry_path: &Path,
    root: &Path,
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
        collect_entry(&entry.path(), root, out)?;
    }
    Ok(())
}

/// The frontmatter, opening fence included and closing fence left out, and the body after it.
fn split_frontmatter<'a>(file: &str, text: &'a str) -> Result<(&'a str, &'a str), Vec<Diagnostic>> {
    let rest = match text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    {
        Some(rest) => rest,
        None => {
            return Err(vec![Diagnostic::schema_error(
                file,
                "this file has no YAML frontmatter",
                "start with a --- line and close the header with ---",
            )
            .at_line(1, Some(1))]);
        }
    };
    let fence_end = text.len() - rest.len();
    if let Some(index) = rest.find("\n---\n") {
        return Ok((&text[..fence_end + index], &rest[index + 5..]));
    }
    if let Some(index) = rest.find("\n---\r\n") {
        return Ok((&text[..fence_end + index], &rest[index + 6..]));
    }
    if rest.ends_with("\n---") {
        return Ok((&text[..text.len() - 4], ""));
    }
    Err(vec![Diagnostic::schema_error(
        file,
        "this file has no closing frontmatter fence",
        "close the header with a --- line",
    )
    .at_line(1, Some(1))])
}
