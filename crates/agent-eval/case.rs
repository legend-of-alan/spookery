//! A case folder: `case.json` and `seats.jsonl`, read and checked before any trial plays it.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use spookery_protocol::ClientMessage;

/// One case, read from its folder.
pub(crate) struct Case {
    /// The case folder's name.
    pub(crate) id: String,
    /// The pack each trial starts from a copy of.
    pub(crate) pack_dir: PathBuf,
    /// How many GM turns end a trial.
    pub(crate) gm_turns: NonZeroU32,
    /// The case's `seats.jsonl`, which errors about its lines name.
    pub(crate) seats_path: PathBuf,
    /// The players' lines, in the order they are sent.
    pub(crate) player_lines: Vec<PlayerLine>,
}

/// One line of `seats.jsonl`: a message one player sends.
pub(crate) struct PlayerLine {
    /// The line's number in `seats.jsonl`, counted from 1.
    pub(crate) line_number: usize,
    /// The PC whose connection sends it, the `<actor>` in `player:<actor>`.
    pub(crate) actor_id: String,
    /// The message's own `id`, which its reply names in `reply_to`.
    pub(crate) message_id: String,
    pub(crate) message: ClientMessage,
}

/// `case.json` as written: the pack to start from and how many GM turns end a trial.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setup {
    pack: PathBuf,
    gm_turns: NonZeroU32,
}

/// One line of `seats.jsonl` as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeatsFileLine {
    connection: String,
    send: ClientMessage,
}

impl Case {
    /// Reads the case in `case_dir`. Each error names the file it is about.
    pub(crate) fn read(case_dir: &Path) -> Result<Self, String> {
        let case_path = case_dir.join("case.json");
        let setup: Setup = serde_json::from_str(&read_text(&case_path)?)
            .map_err(|err| format!("{}: {err}", case_path.display()))?;
        let pack_dir = case_dir.join(&setup.pack);
        if !pack_dir.join("state").join("save.yaml").is_file() {
            return Err(format!(
                "{}: pack {} has no state/save.yaml",
                case_path.display(),
                pack_dir.display()
            ));
        }
        let seats_path = case_dir.join("seats.jsonl");
        let player_lines = read_text(&seats_path)?
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
            .map(|(index, line)| parse_player_line(&seats_path, index + 1, line))
            .collect::<Result<_, _>>()?;
        let full_case_dir =
            fs::canonicalize(case_dir).map_err(|err| format!("{}: {err}", case_dir.display()))?;
        let id = full_case_dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Ok(Self {
            id,
            pack_dir,
            gm_turns: setup.gm_turns,
            seats_path,
            player_lines,
        })
    }
}

fn read_text(file_path: &Path) -> Result<String, String> {
    fs::read_to_string(file_path).map_err(|err| format!("{}: {err}", file_path.display()))
}

/// Line `line_number` of `seats_path`: a `send` on a `player:<actor>` connection, with an id.
fn parse_player_line(
    seats_path: &Path,
    line_number: usize,
    line: &str,
) -> Result<PlayerLine, String> {
    let fail = |detail: &str| format!("{}: line {line_number}: {detail}", seats_path.display());
    let seats_file_line: SeatsFileLine =
        serde_json::from_str(line).map_err(|err| fail(&err.to_string()))?;
    let actor_id = (seats_file_line.connection.strip_prefix("player:"))
        .filter(|actor_id| !actor_id.is_empty())
        .ok_or_else(|| {
            fail(&format!(
                "connection {} is not player:<actor>",
                seats_file_line.connection
            ))
        })?;
    let message_id = (seats_file_line.send.id.clone()).ok_or_else(|| fail("the send has no id"))?;
    Ok(PlayerLine {
        line_number,
        actor_id: actor_id.to_string(),
        message_id,
        message: seats_file_line.send,
    })
}
