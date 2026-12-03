//! Where the next journal line goes, and the encoded lines a commit appends there.

use std::path::{Path, PathBuf};

use crate::store;
use crate::store::bundle;
use crate::store::journal::{self, Error};
use crate::store::line::{self, Cursor};
use crate::store::records;
use crate::Reason;

/// Where the next line goes: the bundle text so far, and the cursor its lines have come to.
pub(crate) struct Tip {
    pub(crate) path: PathBuf,
    text: Vec<u8>,
    cursor: Cursor,
    last_check: Option<String>,
}

impl Tip {
    /// The chain the next line follows.
    pub(crate) fn chain(&self) -> &str {
        &self.cursor.chain
    }

    /// The check stored with the open bundle's last line. `None` when the bundle is new.
    pub(crate) fn last_check(&self) -> Option<&str> {
        self.last_check.as_deref()
    }
}

/// The tip the next line goes to: the open bundle's end, or a new bundle that starts at
/// `state_rev` and `round_index`, after the chain the last bundle ends at.
pub(crate) fn read(pack: &Path, state_rev: u64, round_index: u64) -> Result<Tip, Error> {
    let path = journal::build_next_bundle_path(pack);
    if path.is_file() {
        let bundle = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let (lines, _) = journal::read_open_lines(&bundle, &path)?;
        let mut cursor = Cursor::default();
        let mut text = Vec::new();
        for (at, (stored, _)) in lines.iter().enumerate() {
            let line = cursor.name_line(at);
            line::skim(stored.trim_end(), &mut cursor)
                .map_err(|err| journal::name_line_error(&bundle, &line, err))?;
            text.extend(stored.as_bytes());
        }
        if let Some((_, check)) = lines.last() {
            let last_check = Some(check.clone());
            return Ok(Tip {
                path,
                text,
                cursor,
                last_check,
            });
        }
    }
    let mut chain = None;
    for (bundle, path) in journal::list_bundles(pack)?.iter().rev() {
        if let Some(last) = journal::read_bundle_entries(bundle, path)?.last() {
            chain = Some(last.chain().to_string());
            break;
        }
    }
    let chain = match chain {
        Some(chain) => chain,
        None => journal::hash_base(pack)?,
    };
    let cursor = Cursor::new(store::RULES_REV, state_rev, round_index, &chain);
    Ok(Tip {
        path,
        text: Vec::new(),
        cursor,
        last_check: None,
    })
}

/// The encoded lines of `entries` after `tip`, each change line checked with the save hash
/// `state_hash` and each checkpoint with its own, and `tip` moved past them. The first chain of
/// each is filled in its record.
pub(crate) fn commit(
    entries: &mut [records::Record],
    state_hash: &str,
    tip: &mut Tip,
) -> Result<Vec<u8>, Reason> {
    let mut encoded = Vec::new();
    for entry in entries {
        let prev = tip.cursor.chain.clone();
        let stored = line::encode(entry, &mut tip.cursor)?;
        let check = bundle::compute_check(&tip.cursor.chain, state_hash);
        let stored = format!("{stored}\n");
        encoded.extend(bundle::encode_open_line(
            &tip.text,
            stored.as_bytes(),
            &check,
        )?);
        tip.text.extend(stored.as_bytes());
        entry.set_prev(prev);
        entry.set_chain(tip.cursor.chain.clone());
        if let records::Record::Change(record) = entry {
            record.check = check;
        }
    }
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::records::Record;

    #[test]
    fn a_committed_line_reads_back_with_its_chain_and_check_and_a_torn_one_is_left_out() {
        let text = include_str!("../../fixtures/round.jsonl");
        let mut cursor = Cursor::default();
        let mut entries: Vec<Record> = (text.lines())
            .map(|stored| line::decode(stored, &mut cursor).unwrap())
            .collect();
        let mut tip = Tip {
            path: PathBuf::new(),
            text: Vec::new(),
            cursor: line::read_start(text.lines().next().unwrap()).unwrap(),
            last_check: None,
        };
        let mut encoded = commit(&mut entries, "blake2s:dd", &mut tip).unwrap();
        let (lines, end) = bundle::decode_open_lines(&encoded).unwrap();
        assert_eq!(end, encoded.len());
        let stored: String = lines.iter().map(|(stored, _)| stored.as_str()).collect();
        assert_eq!(stored, text);
        assert!(bundle::ends_with_checkpoint(&encoded));
        let mut unmarked = encoded.clone();
        unmarked[0] ^= 1;
        let refused = bundle::decode_open_lines(&unmarked).unwrap_err();
        assert!(refused.contains("checkpoint mark"), "{refused}");
        let Record::Change(first) = &entries[0] else {
            panic!("not a change line");
        };
        assert_eq!(
            lines[0].1,
            bundle::compute_check(&first.chain, "blake2s:dd")
        );
        assert!(
            encoded.len() < text.len(),
            "{} of {}",
            encoded.len(),
            text.len()
        );
        encoded.extend(br#"{"torn":"#);
        let (torn, end) = bundle::decode_open_lines(&encoded).unwrap();
        assert_eq!((torn.len(), end), (3, encoded.len() - 8));
        let last = encoded.len() - 9;
        encoded[last] ^= 0xff;
        assert!(bundle::decode_open_lines(&encoded[..encoded.len() - 8]).is_err());
    }
}
