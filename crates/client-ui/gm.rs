//! The human GM: typed lines go out as commands, and each message comes back as text. A dropped
//! connection opens again and takes the GM claim back by its token.

use std::io::{self, Write};
use std::net::SocketAddr;

use serde_json::{json, Value};

use crate::protocol::{HostMessage, HostPayload, Reason, Refusal};
use crate::text;
use crate::Error;
use spookery_client_net::ws;

const HELP: &str = "\
Commands:
  status
      Which PCs are claimed, and the queue.
  perceive <actor>
      What that actor sees. A bare actor id.
  perceive {\"scope\": {\"place\": \"docks_shop\"}}
      One place, with every exit and who is there.
  perceive {\"scope\": \"world\"}
      The world's meters, and every place with its exits.
  say <text>
      Speak to everyone in the session.
  say as <npc> <text>
      Speak as that NPC to the place it stands in.
  queue <actor> <verb> [target]
      Queue a verb. A target is a place id or an actor id.
  commit
      Commit the queue as one round.
  <command> {...}
      Send a command with these JSON arguments, such as
      say {\"to\": {\"place\": \"docks_shop\"}, \"text\": \"...\"}.
  release
      Release the GM claim.
  help
      Show these commands.
A command the host does not list, or arguments it cannot read, is not sent.";

/// Runs the human GM client on `/gm` at `addr` until the GM claim is released, or its
/// connection drops and the claim cannot be taken back by its token.
pub async fn run(addr: SocketAddr, raw: bool) -> Result<(), Error> {
    let (mut connection, hello) = match ws::Connection::open(addr, "gm").await {
        Err(ws::Error::Refused(refusal)) => {
            return Err(Error::Message(text::render_refusal(&refusal, raw)))
        }
        opened => opened?,
    };
    if raw {
        print_line(&hello.to_text());
    }
    let (commands, claim_token) = match hello.payload {
        HostPayload::Hello {
            commands, token, ..
        } => (commands, token),
        _ => (Vec::new(), String::new()),
    };
    let mut last_seq = 0;
    print_line(HELP);
    let mut input = crate::spawn_stdin_reader();
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    loop {
        tokio::select! {
            message = connection.recv() => match message {
                Some(Ok(message)) => {
                    last_seq = message.seq.unwrap_or(last_seq);
                    if show(&message, raw) {
                        return Ok(());
                    }
                }
                Some(Err(err @ ws::Error::Unreadable(_))) => eprint_line(&err.to_string()),
                Some(Err(ws::Error::Io(_))) | None => {
                    let reconnected = tokio::select! {
                        reconnected = reconnect(addr, &mut connection, &claim_token, last_seq, raw) => reconnected?,
                        _ = &mut ctrl_c => return Ok(()),
                    };
                    let Some(messages) = reconnected else {
                        return Ok(());
                    };
                    if !raw && messages.iter().any(is_truncated_status) {
                        print_line(text::gm::MISSED_MESSAGES_DROPPED);
                    }
                    for message in messages {
                        last_seq = message.seq.unwrap_or(last_seq);
                        if show(&message, raw) {
                            return Ok(());
                        }
                    }
                }
                Some(Err(err)) => return Err(err.into()),
            },
            _ = &mut ctrl_c => return Ok(connection.release().await?),
            line = input.recv() => {
                let Some(line) = line else {
                    return Ok(connection.release().await?);
                };
                match parse_command(&line) {
                    None => {}
                    Some(("help", _)) => print_line(HELP),
                    Some((command, _)) if !commands.iter().any(|known| known == command) => {
                        eprint_line(&text::render_refusal(&Refusal::from(Reason::NotInSpec), raw));
                    }
                    Some((command, Some(args))) => {
                        connection.send(command, args).await?;
                    }
                    Some((_, None)) => {
                        eprint_line(&text::render_refusal(&Refusal::from(Reason::Schema), raw));
                    }
                }
            }
        }
    }
}

/// Opens `/gm` again and takes the GM claim back by `claim_token`, after `last_seq`, in place of
/// `connection`. Returns the messages up to the claim's `status` reply, or `None` when there is
/// no token or `spook run` is gone. A refused or failed claim is the error the run ends with.
async fn reconnect(
    addr: SocketAddr,
    connection: &mut ws::Connection,
    claim_token: &str,
    last_seq: u64,
    raw: bool,
) -> Result<Option<Vec<HostMessage>>, Error> {
    if claim_token.is_empty() {
        return Ok(None);
    }
    match ws::Connection::claim_gm_by_token(addr, claim_token, last_seq).await {
        Ok((new_connection, messages)) => {
            *connection = new_connection;
            Ok(Some(messages))
        }
        Err(ws::Error::Open(error)) => {
            tracing::debug!(%error, "could not connect to the host again");
            Ok(None)
        }
        Err(ws::Error::Refused(refusal)) => {
            Err(Error::Message(text::render_refusal(&refusal, raw)))
        }
        Err(error) => Err(error.into()),
    }
}

/// A `status` that says older missed messages were dropped.
fn is_truncated_status(message: &HostMessage) -> bool {
    matches!(&message.payload, HostPayload::Status(status) if status.is_missed_truncated)
}

/// Print one message: its JSON in raw mode, its text otherwise. A refusal also goes to
/// stderr. True once the GM claim is released.
fn show(message: &HostMessage, raw: bool) -> bool {
    if raw {
        print_line(&message.to_text());
    }
    match &message.payload {
        HostPayload::Refused(refusal) => eprint_line(&text::render_refusal(refusal, raw)),
        HostPayload::Released => return true,
        payload if !raw => {
            let shown = text::gm::render(payload);
            if !shown.is_empty() {
                print_line(&shown);
            }
        }
        _ => {}
    }
    false
}

fn print_line(line: &str) {
    println!("{line}");
    let _ = io::stdout().flush();
}

fn eprint_line(line: &str) {
    eprintln!("{line}");
    let _ = io::stderr().flush();
}

/// The command a typed line names and its arguments, or `None` for an empty line. A JSON object
/// after the command is sent as it is. Otherwise `say`, `perceive`, `queue` and `commit` read the
/// rest of the line (`say as <npc> <text>` speaks as that NPC, heard where it stands), and any
/// other command takes nothing after it. No arguments means the command
/// cannot read that line.
fn parse_command(line: &str) -> Option<(&str, Option<Value>)> {
    let line = line.trim();
    let (command, rest) = line
        .split_once(' ')
        .map_or((line, ""), |(command, rest)| (command, rest.trim()));
    if command.is_empty() {
        return None;
    }
    if rest.starts_with('{') {
        let args = serde_json::from_str(rest).ok().filter(Value::is_object);
        return Some((command, args));
    }
    let parts: Vec<&str> = rest.split_whitespace().collect();
    let args = match (command, parts.as_slice()) {
        ("say", ["as", npc, _, ..]) => rest
            .strip_prefix("as")
            .map(str::trim_start)
            .and_then(|rest| rest.strip_prefix(npc))
            .map(|text| json!({ "as": npc, "text": text.trim_start() })),
        ("say", [_, ..]) => Some(json!({ "to": "session", "text": rest })),
        ("perceive", [actor]) => Some(json!({ "scope": { "actor": actor } })),
        ("queue", [actor, verb_id]) => Some(json!({ "actor": actor, "verb": verb_id })),
        ("queue", [actor, verb_id, target]) => {
            Some(json!({ "actor": actor, "verb": verb_id, "target": target }))
        }
        ("commit", []) => Some(json!({ "include_round": true })),
        ("say" | "perceive" | "queue" | "commit", _) => None,
        (_, []) => Some(json!({})),
        _ => None,
    };
    Some((command, args))
}
