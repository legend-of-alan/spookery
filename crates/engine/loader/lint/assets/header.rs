//! The start of an asset file, which says what the file is and how large.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path};

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Bytes read from the start of an asset. A PNG's size ends at byte 24, and a binary glTF header at
/// byte 12.
const HEADER_BYTES: u64 = 24;

/// Why one asset is refused and how to fix it, before its file and key path are known.
pub(super) struct AssetError {
    pub(super) message: String,
    pub(super) hint: &'static str,
}

impl AssetError {
    pub(super) fn new(message: String, hint: &'static str) -> Self {
        Self { message, hint }
    }
}

/// The start of an asset file, at most `HEADER_BYTES` of it.
pub(super) struct Header<'f> {
    file: &'f str,
    content: Vec<u8>,
    /// How long the whole file is.
    file_bytes: u64,
}

/// The header of the asset at `file`, a path from `root`, which must lead to a file inside it.
pub(super) fn read<'f>(root: &Path, file: &'f str) -> Result<Header<'f>, AssetError> {
    let build_outside_error = || {
        AssetError::new(
            format!("the path '{file}' leaves the pack"),
            "write a path that stays inside the pack, with / and no ..",
        )
    };
    let is_plain = Path::new(file)
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    if !is_plain || file.contains('\\') {
        return Err(build_outside_error());
    }
    let build_missing_error = |_| {
        AssetError::new(
            format!("{file} is missing"),
            "add the file, or fix its path",
        )
    };
    let asset_path = fs::canonicalize(root.join(file)).map_err(build_missing_error)?;
    if !asset_path.starts_with(fs::canonicalize(root).map_err(build_missing_error)?) {
        return Err(build_outside_error());
    }
    let mut content = Vec::new();
    let file_bytes = File::open(&asset_path)
        .and_then(|asset| {
            let file_bytes = asset.metadata()?.len();
            asset.take(HEADER_BYTES).read_to_end(&mut content)?;
            Ok(file_bytes)
        })
        .map_err(|_| {
            AssetError::new(format!("{file} could not be read"), "name a readable file")
        })?;
    Ok(Header {
        file,
        content,
        file_bytes,
    })
}

impl Header<'_> {
    /// Refuses a file that is not binary glTF 2.0 of the length its header gives.
    pub(super) fn check_glb(&self) -> Result<(), AssetError> {
        let read_u32 = |at: usize| {
            let bytes = self.content.get(at..at + 4)?;
            bytes.try_into().ok().map(u32::from_le_bytes)
        };
        let is_glb = self.content.starts_with(b"glTF")
            && read_u32(4) == Some(2)
            && read_u32(8).map(u64::from) == Some(self.file_bytes);
        is_glb.then_some(()).ok_or_else(|| {
            AssetError::new(
                format!("{} is not a whole binary glTF 2.0 file", self.file),
                "export the scene as .glb",
            )
        })
    }

    /// The width and height of a PNG, each 1 or more.
    pub(super) fn read_png_size(&self) -> Result<(u32, u32), AssetError> {
        let read_u32 = |at: usize| {
            let bytes = self.content.get(at..at + 4)?;
            bytes.try_into().ok().map(u32::from_be_bytes)
        };
        let is_png =
            self.content.starts_with(PNG_SIGNATURE) && self.content.get(12..16) == Some(b"IHDR");
        (read_u32(16).zip(read_u32(20)))
            .filter(|(width, height)| is_png && *width > 0 && *height > 0)
            .ok_or_else(|| {
                AssetError::new(
                    format!("{} is not a PNG", self.file),
                    "export the image as .png",
                )
            })
    }
}
