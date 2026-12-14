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
    pub(crate) gm_turn_count: NonZeroU32,
    /// The facts the GM's speech must hold, at least one.
    pub(crate) recalled_facts: Vec<String>,
    /// The facts the GM's speech must not hold.
    pub(crate) forbidden_facts: Vec<String>,
    /// The path of the case's `seats.jsonl`, named in errors about its lines.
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
    /// The message to send. Its `id` is always set, and its reply names it in `reply_to`.
    pub(crate) message: ClientMessage,
}

/// `case.json` as written: the pack to start from, how many GM turns end a trial, and the
/// facts the GM's speech must and must not hold.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileJson {
    pack: PathBuf,
    gm_turns: NonZeroU32,
    recall: Vec<String>,
    #[serde(default)]
    forbid: Vec<String>,
}

/// One line of `seats.jsonl` as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlayerLineJson {
    connection: String,
    send: ClientMessage,
}

impl Case {
    /// Reads the case in `dir`. Each error names the file it is about.
    pub(crate) fn read(dir: &Path) -> Result<Self, String> {
        let case_json_path = dir.join("case.json");
        let json: FileJson = serde_json::from_str(&read_text(&case_json_path)?)
            .map_err(|err| format!("{}: {err}", case_json_path.display()))?;
        if json.recall.is_empty() {
            return Err(format!("{}: recall is empty", case_json_path.display()));
        }
        let lists = [("recall", &json.recall), ("forbid", &json.forbid)];
        for (key, facts) in lists {
            if facts.iter().any(|fact| fact.trim().is_empty()) {
                return Err(format!(
                    "{}: {key} holds an empty string",
                    case_json_path.display()
                ));
            }
        }
        let pack_dir = dir.join(&json.pack);
        if !pack_dir.join("state").join("save.yaml").is_file() {
            return Err(format!(
                "{}: pack {} has no state/save.yaml",
                case_json_path.display(),
                pack_dir.display()
            ));
        }
        let seats_path = dir.join("seats.jsonl");
        let player_lines = read_text(&seats_path)?
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
            .map(|(index, line)| parse_player_line(&seats_path, index + 1, line))
            .collect::<Result<_, _>>()?;
        let full_dir = fs::canonicalize(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
        let id = full_dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Ok(Self {
            id,
            pack_dir,
            gm_turn_count: json.gm_turns,
            recalled_facts: json.recall,
            forbidden_facts: json.forbid,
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
    let line_error = |cause: &str| format!("{}: line {line_number}: {cause}", seats_path.display());
    let player_line_json: PlayerLineJson =
        serde_json::from_str(line).map_err(|err| line_error(&err.to_string()))?;
    let actor_id = (player_line_json.connection.strip_prefix("player:"))
        .filter(|actor_id| !actor_id.is_empty())
        .ok_or_else(|| {
            line_error(&format!(
                "connection {} is not player:<actor>",
                player_line_json.connection
            ))
        })?;
    if player_line_json.send.id.is_none() {
        return Err(line_error("the send has no id"));
    }
    Ok(PlayerLine {
        line_number,
        actor_id: actor_id.to_string(),
        message: player_line_json.send,
    })
}
