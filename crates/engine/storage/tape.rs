//! The session tape at `state/tape.jsonl`.

use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::storage::durability::{fsync_dir, refuse_io, write_atomic};
use crate::Reason;
use spookery_protocol::{Audience, Speaker};

/// Size bound for `state/tape.jsonl`. An append that would pass it first drops the oldest half.
const MAX_BYTES: u64 = 1024 * 1024;

/// How many lines of speech a new claim's scrollback carries.
const SCROLLBACK_LINES: usize = 256;

/// One tape line, written by the engine and relayed by the host to players and the GM.
/// Field order is the order of the bytes on disk.
/// `from` is stored as the `Speaker`'s text, and `to` as the `Audience` is on the wire.
/// `from_name` is the speaking actor's name, left out when the GM speaks as itself. Any other
/// missing key is not a tape line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub seq: u64,
    pub from: Speaker,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from_name: String,
    pub to: Audience,
    /// Who heard it, as in [`spookery_protocol::Speech::recipient_ids`].
    #[serde(rename = "recipients")]
    pub recipient_ids: Vec<String>,
    pub text: String,
    pub round_index: u64,
    pub world_time: u64,
}

/// The JSON object written as one tape line, without the trailing newline.
pub fn emit(speech: &Line) -> String {
    serde_json::to_string(speech).expect("tape json")
}

/// Append one tape line. The pack lock makes the host the only writer.
/// `seq` is set one past the last complete line. Drops a trailing partial line and opens no
/// round. When the line would pass `MAX_BYTES`, the oldest whole lines go first, keeping the
/// newest half.
pub(crate) fn append(root: &Path, mut speech: Line) -> Result<Line, Reason> {
    let state = root.join("state");
    fs::create_dir_all(&state).map_err(refuse_io)?;
    let path = state.join("tape.jsonl");
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(refuse_io)?;
    let len = file.metadata().map_err(refuse_io)?.len();
    if len > MAX_BYTES {
        return Err(Reason::OutOfRange);
    }
    let bytes = fs::read(&path).map_err(refuse_io)?;
    let mut lines = bytes.rsplit(|byte| *byte == b'\n');
    let torn = lines.next().unwrap_or_default();
    let end = (bytes.len() - torn.len()) as u64;
    let last_seq = match lines.next() {
        Some(last) => {
            let last = last.strip_suffix(b"\r").unwrap_or(last);
            parse(std::str::from_utf8(last).map_err(|_| Reason::Schema)?)?.seq
        }
        None => 0,
    };
    speech.seq = last_seq.checked_add(1).ok_or(Reason::OutOfRange)?;
    let mut stored = emit(&speech);
    if stored.is_empty() || stored.bytes().any(|byte| byte == b'\n' || byte == b'\r') {
        return Err(Reason::Schema);
    }
    stored.push('\n');
    if end + stored.len() as u64 > MAX_BYTES {
        let from = end.saturating_sub(MAX_BYTES / 2) as usize;
        let start = bytes[from..end as usize]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(end as usize, |index| from + index + 1);
        let mut kept = bytes[start..end as usize].to_vec();
        kept.extend_from_slice(stored.as_bytes());
        write_atomic(&path, &kept)?;
        return Ok(speech);
    }
    if end != len {
        file.set_len(end).map_err(refuse_io)?;
    }
    file.seek(SeekFrom::End(0)).map_err(refuse_io)?;
    file.write_all(stored.as_bytes()).map_err(refuse_io)?;
    file.sync_all().map_err(refuse_io)?;
    fsync_dir(&state)?;
    Ok(speech)
}

/// The newest `SCROLLBACK_LINES` tape lines whose recipients include `player`, oldest first.
/// The filter runs before the limit.
pub(crate) fn read_recent(root: &Path, player: &str) -> Result<Vec<Line>, Reason> {
    let mut matched = Vec::new();
    for speech in read(root)? {
        if speech.recipient_ids.iter().any(|id| id == player) {
            matched.push(speech);
        }
    }
    let skip = matched.len().saturating_sub(SCROLLBACK_LINES);
    Ok(matched.split_off(skip))
}

/// Every complete tape line, oldest first. A missing file is empty. A trailing partial line is
/// not a tape line. A complete line that does not parse is `SCHEMA`. Past 1 MiB is `OUT_OF_RANGE`.
pub(crate) fn read(root: &Path) -> Result<Vec<Line>, Reason> {
    let path = root.join("state/tape.jsonl");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let len = fs::metadata(&path).map_err(refuse_io)?.len();
    if len > MAX_BYTES {
        return Err(Reason::OutOfRange);
    }
    let bytes = fs::read(&path).map_err(refuse_io)?;
    let Some(last_nl) = bytes.iter().rposition(|byte| *byte == b'\n') else {
        return Ok(Vec::new());
    };
    let text = std::str::from_utf8(&bytes[..=last_nl]).map_err(|_| Reason::Schema)?;
    let mut lines = Vec::new();
    for stored in text.split_inclusive('\n') {
        let stored = stored.strip_suffix('\n').unwrap_or(stored);
        let stored = stored.strip_suffix('\r').unwrap_or(stored);
        lines.push(parse(stored)?);
    }
    Ok(lines)
}

fn parse(stored: &str) -> Result<Line, Reason> {
    serde_json::from_str(stored).map_err(|_| Reason::Schema)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use spookery_protocol::{Audience, Speaker};

    use crate::storage::tape;
    use crate::testing::create_fresh_dir;
    use crate::Reason;

    #[test]
    fn an_appended_speech_keeps_the_tape_bytes() {
        let root = create_fresh_dir("tape-bytes");
        let appended = tape::append(&root, build_sample_speech(0, "rowan", "line0")).unwrap();
        let bytes = fs::read(root.join("state/tape.jsonl")).unwrap();
        let stored = "{\"seq\":1,\"from\":\"gm\",\"to\":{\"actor\":\"rowan\"},\"recipients\":[\"rowan\"],\"text\":\"line0\",\"round_index\":0,\"world_time\":1080}\n";
        assert_eq!(bytes, stored.as_bytes());
        assert_eq!(tape::parse(stored.trim_end()).unwrap(), appended);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_tape_past_one_mib_is_out_of_range() {
        let root = create_fresh_dir("tape-cap-bytes");
        let path = root.join("state/tape.jsonl");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![b'\n'; (tape::MAX_BYTES as usize) + 1]).unwrap();
        assert_eq!(tape::read(&root).unwrap_err(), Reason::OutOfRange);
        let _ = fs::remove_dir_all(&root);
    }

    fn build_sample_speech(seq: u64, player: &str, text: &str) -> tape::Line {
        tape::Line {
            seq,
            from: Speaker::Gm,
            from_name: String::new(),
            to: Audience::Actor(player.to_string()),
            recipient_ids: vec![player.to_string()],
            text: text.to_string(),
            round_index: 0,
            world_time: 1080,
        }
    }
}
