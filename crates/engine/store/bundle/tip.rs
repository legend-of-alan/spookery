//! Where the next journal line goes, and the encoded lines a commit appends there.

use std::path::{Path, PathBuf};

use crate::store;
use crate::store::journal;
use crate::store::journal::encoding;
use crate::store::journal::line;
use crate::Reason;

/// Where the next line goes: the bundle text so far, and the position its lines have come to.
pub(crate) struct Tip {
    pub(crate) bundle_path: PathBuf,
    text: Vec<u8>,
    position: encoding::Position,
    /// The text hash of the open bundle's last line. `None` when the bundle is new.
    last_text_hash: Option<String>,
    /// The state checksum stored with the open bundle's last line. `None` when the bundle is new.
    last_state_checksum: Option<String>,
}

impl Tip {
    /// The tip of a new bundle at `bundle_path`, whose first line starts at `position`.
    pub(crate) fn new(bundle_path: PathBuf, position: encoding::Position) -> Self {
        Self {
            bundle_path,
            text: Vec::new(),
            position,
            last_text_hash: None,
            last_state_checksum: None,
        }
    }

    /// Whether the open bundle ends at a line that reached the save hash `state_hash`, as its
    /// stored state checksum says. A new bundle follows any save.
    pub(crate) fn follows(&self, state_hash: &str) -> bool {
        match (&self.last_text_hash, &self.last_state_checksum) {
            (Some(text_hash), Some(state_checksum)) => {
                journal::line::compute_state_checksum(text_hash, state_hash) == *state_checksum
            }
            _ => true,
        }
    }
}

/// The tip the next line goes to: the open bundle's end, or a new bundle that starts at
/// `state_rev` and `round_index`.
pub(crate) fn read(pack: &Path, state_rev: u64, round_index: u64) -> Result<Tip, journal::Error> {
    let bundle_path = store::bundle::build_next_path(pack);
    if bundle_path.is_file() {
        let bundle = bundle_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let (lines, _) = store::bundle::read_open_texts(&bundle, &bundle_path)?;
        let mut position = encoding::Position::default();
        let mut text = Vec::new();
        for (at, (stored, _)) in lines.iter().enumerate() {
            encoding::advance(stored.trim_end(), &mut position)
                .map_err(|err| store::bundle::name_line_error(&bundle, &position, at, err))?;
            text.extend(stored.as_bytes());
        }
        if let Some((stored, state_checksum)) = lines.last() {
            return Ok(Tip {
                bundle_path,
                text,
                position,
                last_text_hash: Some(encoding::hash_text(stored)),
                last_state_checksum: Some(state_checksum.clone()),
            });
        }
    }
    let position = encoding::Position::new(state_rev, round_index);
    Ok(Tip::new(bundle_path, position))
}

/// The encoded lines of `lines` after `tip`, each stored with the state checksum of its text hash
/// and the save hash `state_hash`, and `tip` moved past them. Each change line gets its state
/// checksum and text hash.
pub(crate) fn encode_lines(
    lines: &mut [line::Line],
    state_hash: &str,
    tip: &mut Tip,
) -> Result<Vec<u8>, Reason> {
    let mut encoded = Vec::new();
    for line in lines {
        let stored = encoding::encode(line, &mut tip.position)?;
        let text_hash = encoding::hash_text(&stored);
        let state_checksum = journal::line::compute_state_checksum(&text_hash, state_hash);
        encoded.extend(journal::compression::encode_open_line(
            &mut tip.text,
            &(stored + "\n"),
            &state_checksum,
        )?);
        if let line::Line::Change(change) = line {
            change.text_hash = text_hash;
            change.state_checksum = state_checksum;
        }
    }
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::journal::line;

    #[test]
    fn a_committed_line_reads_back_with_its_state_checksum_and_a_torn_one_is_left_out() {
        let text = include_str!("../../fixtures/round.jsonl");
        let mut position = encoding::Position::default();
        let mut decoded: Vec<line::Line> = (text.lines())
            .map(|stored| encoding::decode(stored, &mut position).unwrap())
            .collect();
        let start = encoding::read_start(text.lines().next().unwrap()).unwrap();
        let mut tip = Tip::new(PathBuf::new(), start);
        let mut encoded = encode_lines(&mut decoded, "blake2s:dd", &mut tip).unwrap();
        let (lines, end) = journal::compression::decode_open_lines(&encoded).unwrap();
        assert_eq!(end, encoded.len());
        let stored: String = lines.iter().map(|(stored, _)| stored.as_str()).collect();
        assert_eq!(stored, text);
        assert!(journal::compression::ends_with_checkpoint(&encoded));
        let mut unmarked = encoded.clone();
        unmarked[0] ^= 1;
        let refused = journal::compression::decode_open_lines(&unmarked).unwrap_err();
        assert!(refused.contains("checkpoint mark"), "{refused}");
        let line::Line::Change(first) = &decoded[0] else {
            panic!("not a change line");
        };
        assert_eq!(
            lines[0].1,
            journal::line::compute_state_checksum(&first.text_hash, "blake2s:dd")
        );
        assert!(
            encoded.len() < text.len(),
            "{} of {}",
            encoded.len(),
            text.len()
        );
        encoded.extend(br#"{"torn":"#);
        let (torn, end) = journal::compression::decode_open_lines(&encoded).unwrap();
        assert_eq!((torn.len(), end), (3, encoded.len() - 8));
        let last = encoded.len() - 9;
        encoded[last] ^= 0xff;
        assert!(journal::compression::decode_open_lines(&encoded[..encoded.len() - 8]).is_err());
    }
}
