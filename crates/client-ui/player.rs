//! The human player: claims a PC, turns typed lines into commands, and shows each message as
//! lines or in the game window. Quitting releases the PC. A dropped connection opens again and
//! takes it back by its claim token. Opens a fresh connection after the PC choice, so a slow
//! choice never trips the first-message deadline. If the host is gone, returns
//! `ExitReason::HostClosed` so the caller can print `host closed` after the terminal is restored.

use std::net::SocketAddr;
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::protocol::{self, AssetBundle, HostMessage, HostPayload, Reason, Refusal};
use crate::terminal::Terminal;
use crate::text;
use crate::Error;
use spookery_client_net::{assets, ws};

/// How the player client exited.
pub enum ExitReason {
    /// The player left, releasing their PC if they held one.
    PlayerLeft,
    /// `spook run` was gone when the client opened a connection again.
    HostClosed,
}

/// Connects, claims a PC, and runs until the player leaves or the host closes. The pack's assets
/// are fetched while the player picks a PC, and kept under `cache_dir` when there is one.
pub async fn run(
    addr: SocketAddr,
    terminal: &mut Terminal,
    cache_dir: Option<PathBuf>,
) -> Result<ExitReason, Error> {
    let (connection, login) = ws::Connection::open(addr, "player").await?;
    let commands = match &login.payload {
        HostPayload::Login { commands, .. } => commands
            .iter()
            .filter(|command| *command != "claim" && *command != "release")
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    terminal.show(&login, None)?;
    drop(connection);
    let asset_bundle = match login.payload {
        HostPayload::Login { asset_bundle, .. } => asset_bundle,
        _ => None,
    };
    let keeping = asset_bundle
        .zip(cache_dir)
        .map(|(bundle, cache_dir)| tokio::spawn(keep_assets(addr, bundle, cache_dir)));
    let Some(pc_choice) = terminal.next_line(None, &commands).await? else {
        return Ok(ExitReason::PlayerLeft);
    };
    if let Some(keeping) = keeping {
        let _ = keeping.await;
    }
    let actor_id = pc_choice.trim();
    if actor_id.is_empty() {
        return Err(Error::Message("SCHEMA".into()));
    }
    let mut connection = ws::Connection::open(addr, "player").await?.0;
    let args = json!({ "actor": actor_id });
    let (mut view, mut claim_token) = claim_pc(&mut connection, args, terminal, None).await?;
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    loop {
        let unsent = tokio::select! {
            message = connection.recv() => match message {
                Some(Ok(message)) => {
                    if let HostPayload::ActorView(new_view) = &message.payload {
                        view = (**new_view).clone();
                    }
                    terminal.show(&message, Some(&view))?;
                    continue;
                }
                Some(Err(ws::Error::Io(_))) | None => None,
                Some(Err(err)) => return Err(err.into()),
            },
            _ = &mut ctrl_c => break,
            line = terminal.next_line(Some(&view), &commands) => {
                let Some(line) = line? else {
                    break;
                };
                if line.trim() == "quit" {
                    break;
                }
                let Some((command, args)) = parse_command(&line, &view) else {
                    continue;
                };
                if !commands.iter().any(|known| known == command) {
                    terminal.show(
                        &HostMessage {
                            id: None,
                            seq: None,
                            reply_to: None,
                            payload: HostPayload::Refused(Refusal::from(Reason::NotInSpec)),
                        },
                        Some(&view),
                    )?;
                    continue;
                }
                match connection.send(command, args.clone()).await {
                    Ok(_) => continue,
                    Err(ws::Error::Io(_)) => Some((command.to_string(), args)),
                    Err(err) => return Err(err.into()),
                }
            }
        };
        if !reconnect(addr, &mut connection, &mut view, &mut claim_token, terminal).await? {
            return Ok(ExitReason::HostClosed);
        }
        if let Some((command, args)) = unsent {
            connection.send(&command, args).await?;
        }
    }
    connection.release().await?;
    Ok(ExitReason::PlayerLeft)
}

/// Keeps the assets `bundle` names under `cache_dir`. The terminal draws none of them, so play goes
/// on without them.
async fn keep_assets(addr: SocketAddr, bundle: AssetBundle, cache_dir: PathBuf) {
    if let Err(error) = assets::fetch(addr, &bundle, &cache_dir).await {
        tracing::warn!(%error, "the pack's assets are not kept");
    }
}

/// Opens a connection again and takes the PC back by its claim token, after the last `seq` shown.
/// Replaces the live connection, view and claim token only when that succeeds. `false` when
/// `spook run` is gone, leaving those live values untouched.
async fn reconnect(
    addr: SocketAddr,
    connection: &mut ws::Connection,
    view: &mut protocol::ActorView,
    claim_token: &mut String,
    terminal: &mut Terminal,
) -> Result<bool, Error> {
    let mut new_connection = match ws::Connection::open(addr, "player").await {
        Ok((connection, _)) => connection,
        Err(error) => {
            tracing::debug!(%error, "could not connect to the host again");
            return Ok(false);
        }
    };
    let args = json!({ "token": claim_token.as_str(), "last_seq": terminal.last_seq() });
    let (new_view, new_claim_token) =
        claim_pc(&mut new_connection, args, terminal, Some(view.clone())).await?;
    *connection = new_connection;
    *view = new_view;
    *claim_token = new_claim_token;
    Ok(true)
}

/// Sends `claim` with `args` and shows its reply, what it missed, and the first view, all
/// within `ws::CONNECTION_TIMEOUT`. Returns that view and the claim token. A refusal ends the run.
async fn claim_pc(
    connection: &mut ws::Connection,
    args: Value,
    terminal: &mut Terminal,
    mut view: Option<protocol::ActorView>,
) -> Result<(protocol::ActorView, String), Error> {
    let claiming = async {
        let request_id = connection.send("claim", args).await?;
        let mut claim_token = String::new();
        loop {
            let Some(host_message) = connection.recv().await.transpose()? else {
                return Err(Error::Message("NOT_IN_SPEC".into()));
            };
            if let HostPayload::Refused(refusal) = &host_message.payload {
                if host_message.reply_to.as_deref() == Some(request_id.as_str()) {
                    return Err(Error::Message(text::render_refusal(
                        refusal,
                        terminal.is_raw(),
                    )));
                }
            }
            let missed_messages = match &host_message.payload {
                HostPayload::Claimed {
                    missed_messages, ..
                } => missed_messages.as_slice(),
                _ => &[],
            };
            let messages = std::iter::once(&host_message).chain(missed_messages);
            for message in messages {
                if let HostPayload::ActorView(new_view) = &message.payload {
                    view = Some((**new_view).clone());
                }
                terminal.show(message, view.as_ref())?;
            }
            match host_message.payload {
                HostPayload::Claimed { token, .. } => claim_token = token,
                HostPayload::ActorView(new_view) => return Ok((*new_view, claim_token)),
                _ => {}
            }
        }
    };
    tokio::time::timeout(ws::CONNECTION_TIMEOUT, claiming)
        .await
        .unwrap_or_else(|_| Err(Error::Message("Claiming the character timed out.".into())))
}

/// The command a typed line names, and its arguments. `tell` is the word `say`.
/// `say place <text>` speaks to the place `view` shows. Any other say of two or more words
/// goes to the host as typed, the first word as the actor in `to` and the rest in `text`, and the
/// host finds who it names. Any other first word is a verb with the rest of the line as
/// its target. An empty line names none.
fn parse_command<'l>(line: &'l str, view: &protocol::ActorView) -> Option<(&'l str, Value)> {
    let (command, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
    if command.is_empty() {
        return None;
    }
    if command == "say" || command == "tell" {
        let (head, text) = rest.split_once(' ').unwrap_or((rest, ""));
        let args = if head == "place" && !text.is_empty() {
            json!({ "to": { "place": view.position.place_id }, "text": text })
        } else if !text.is_empty() {
            json!({ "to": { "actor": head }, "text": text })
        } else {
            json!({ "to": "session", "text": rest })
        };
        return Some(("say", args));
    }
    if rest.is_empty() {
        return Some((command, json!({})));
    }
    Some((command, json!({ "target": rest })))
}
