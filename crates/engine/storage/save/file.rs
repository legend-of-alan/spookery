//! Read and write the pack's `save.yaml`, and read the bytes of any file that holds a save, such as
//! the base or a checkpoint.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::diagnostic::Diagnostic;
use crate::game::Save;
use crate::storage::durability::{refuse_io, write_atomic};
use crate::storage::save;
use crate::Reason;

/// The pack's `save.yaml`: its bytes and the save they hold.
pub(crate) struct Contents {
    pub(crate) bytes: Vec<u8>,
    pub(crate) save: Save,
}

/// Read and parse the pack's `save.yaml`. `None` when the pack has no save.
pub(crate) fn read(pack: &Path) -> Result<Option<Contents>, Vec<Diagnostic>> {
    let bytes = match read_bytes(&pack.join(save::FILE)) {
        Ok(bytes) => bytes,
        Err(Reason::NotInSpec) => return Ok(None),
        Err(reason) => {
            let detail = "state/save.yaml could not be read";
            let hint = "check that the file is readable";
            return Err(vec![
                Diagnostic::error(save::FILE, reason, detail, hint).at_key_path("schema")
            ]);
        }
    };
    let save = save::parse_bytes(&bytes)?;
    Ok(Some(Contents { bytes, save }))
}

/// Read a save, the base or a checkpoint file. A missing one is `NOT_IN_SPEC`; any other error is
/// the disk's.
pub(crate) fn read_bytes(file_path: &Path) -> Result<Vec<u8>, Reason> {
    fs::read(file_path).map_err(|err| match err.kind() {
        ErrorKind::NotFound => Reason::NotInSpec,
        _ => refuse_io(err),
    })
}

/// Write `bytes` as the pack's `save.yaml`. The caller holds the write lock.
pub(crate) fn write(pack: &Path, bytes: &[u8]) -> Result<(), Reason> {
    write_atomic(&pack.join(save::FILE), bytes)
}
