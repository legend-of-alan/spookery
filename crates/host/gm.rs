//! The GM commands: how each one runs, and how its MCP tool describes it.

use std::sync::Arc;

use rmcp::handler::server::tool::schema_for_type;
use serde_json::{Map, Value};
use spookery_engine::{tape, ActorId, Presence, Reason};

use super::host::commit_then_fast_forward;
use super::message_payload;
use crate::protocol::{
    parse_args, CommitArgs, HostPayload, NoArgs, PerceiveArgs, QueueArgs, SayArgs, TokenClaimArgs,
};

/// Sent from a GM command's run back to the host, which answers the GM and updates its claims.
pub(super) struct Reply {
    pub(super) payload: HostPayload,
    /// The speech this command put on the tape. The host delivers it, and the GM's copy is
    /// the reply.
    pub(super) speech: Option<tape::Line>,
    /// The GM claim is released once this reply is sent.
    pub(super) release_claim: bool,
    /// Rounds this command committed, the queued round first.
    pub(super) outputs: Vec<spookery_engine::round::Output>,
}

impl Reply {
    fn new(payload: HostPayload) -> Self {
        Self {
            payload,
            speech: None,
            release_claim: false,
            outputs: Vec::new(),
        }
    }

    /// The reply to a refused command.
    pub(super) fn refused(code: Reason) -> Self {
        Self::new(HostPayload::Refused(code.into()))
    }
}

/// Run one GM command but `claim`, which the host runs itself. `presence` is which PCs are
/// claimed. A command that is not one of these is `SCHEMA`.
pub(super) fn run(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    command: &str,
    args: &Map<String, Value>,
) -> Result<Reply, Reason> {
    let args = Some(args);
    match command {
        "status" => status(session, presence, args),
        "perceive" => perceive(session, presence, args),
        "queue" => queue(session, presence, args),
        "say" => say(session, presence, args),
        "commit" => commit(session, presence, args),
        "release" => release(args),
        _ => Err(Reason::Schema),
    }
}

/// What a GM command's MCP tool says about it, and the schema of the command's `args`. `None` for a
/// command that is not a GM command.
pub(super) fn describe(command: &str) -> Option<(&'static str, Arc<Map<String, Value>>)> {
    let described = match command {
        "status" => (
            "status takes no keys. The reply is which PCs are claimed, the queue and the pack.",
            schema_for_type::<NoArgs>(),
        ),
        "perceive" => (
            "perceive requires as. A missing as is UNSCOPED_PERCEIVE.",
            schema_for_type::<PerceiveArgs>(),
        ),
        "queue" => (
            "queue requires actor and verb. A habit row is legal when actor is an npc. A PC a player holds is ACTOR_MISMATCH.",
            schema_for_type::<QueueArgs>(),
        ),
        "say" => (
            "say requires text. to is \"session\", {\"place\": id} or {\"actor\": id}, and may be left out only with as, an NPC's id to speak as that NPC, which then speaks to the place that NPC stands. A supplied from is SCHEMA.",
            schema_for_type::<SayArgs>(),
        ),
        "commit" => (
            "commit requires include_round. session may be a string. The round messages come before the reply.",
            schema_for_type::<CommitArgs>(),
        ),
        "release" => (
            "release takes no keys. The reply is sent after this GM claim is released.",
            schema_for_type::<NoArgs>(),
        ),
        "claim" => (
            "claim requires token, from the hello of the GM that held the claim, and takes last_seq, the last seq it read. It takes the GM claim back within five minutes after that GM's connection dropped, and closes every other GM connection. The result lists the messages it missed, then status. Another token is UNKNOWN_ID.",
            schema_for_type::<TokenClaimArgs>(),
        ),
        _ => return None,
    };
    Some(described)
}

/// GM `say`. `from` is the GM, or the NPC `as` names. A supplied `from` appends nothing.
fn say(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    let args: SayArgs = parse_args(arguments).map_err(|_| Reason::Schema)?;
    let npc_id = args.npc_id.as_deref().map(ActorId::from);
    let speech = session.say_as_gm(presence, npc_id.as_ref(), args.to.as_ref(), &args.text)?;
    let mut reply = Reply::new(HostPayload::Say(message_payload::build_speech(
        &speech, true,
    )));
    reply.speech = Some(speech);
    Ok(reply)
}

fn release(arguments: Option<&Map<String, Value>>) -> Result<Reply, Reason> {
    parse_args::<NoArgs>(arguments).map_err(|_| Reason::Schema)?;
    Ok(Reply {
        release_claim: true,
        ..Reply::new(HostPayload::Released)
    })
}

/// Without `include_round` only an empty queue commits, and it commits no round.
fn commit(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    let include_round = parse_args::<CommitArgs>(arguments)
        .map_err(|_| Reason::Schema)?
        .include_round;
    if !session.queued_intents().is_empty() && !include_round {
        return Err(Reason::NotInSpec);
    }
    let outputs = if include_round {
        commit_then_fast_forward(session, presence)?
    } else {
        Vec::new()
    };
    let payload = message_payload::build_committed(
        session.world().state_rev,
        &presence.actors_present,
        &outputs,
    );
    Ok(Reply {
        outputs,
        ..Reply::new(payload)
    })
}

fn perceive(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    let args: PerceiveArgs = parse_args(arguments).map_err(|_| Reason::Schema)?;
    let viewer_id = args.viewer_id.ok_or(Reason::UnscopedPerceive)?;
    let view = session.perceive(presence, &viewer_id)?;
    Ok(Reply::new(message_payload::build_view(&view)))
}

fn status(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    parse_args::<NoArgs>(arguments).map_err(|_| Reason::Schema)?;
    Ok(Reply::new(read_status(session, presence)))
}

/// The `status` payload: the claims, the queue, who the round waits for, and the pack.
pub(super) fn read_status(
    session: &mut spookery_engine::Session,
    presence: &Presence,
) -> HostPayload {
    message_payload::build_status(
        session.world(),
        presence,
        session.queued_intents(),
        &session.list_waiting_actors(presence),
        session.build_pack_summary(),
    )
}

/// A PC a player holds takes only that player's verbs, so the GM's is `ACTOR_MISMATCH`.
fn queue(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    let call: QueueArgs = parse_args(arguments).map_err(|_| Reason::Schema)?;
    if let Some(actor_id) = &call.actor_id {
        if presence
            .actors_present
            .iter()
            .any(|id| id == actor_id.as_str())
        {
            return Err(Reason::ActorMismatch);
        }
    }
    let target = call.target.clone().filter(|target| !target.is_empty());
    let new_id = || Ok(uuid::Uuid::new_v4().to_string());
    let queued = session.queue_gm_intent(presence, call, new_id)?;
    Ok(Reply::new(HostPayload::Queued {
        intent: queued.id,
        actor_id: queued.actor_id,
        verb_id: queued.verb_id,
        target,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use spookery_engine::testing::copy_pack;

    use spookery_engine::{Presence, Reason};

    use crate::gm;
    use crate::protocol::{QueuedVerb, Role, COMMANDS};

    /// `gm::run` runs each GM command the hello lists but `claim`, which the host runs:
    /// well-formed arguments are not `SCHEMA`, and a command that is not one is.
    #[test]
    fn each_command_runs() {
        let pack = copy_pack("docks", "gm_commands");
        let mut session = spookery_engine::testing::resume(&pack);
        let calls = [
            ("status", json!({})),
            ("perceive", json!({"as": "rowan"})),
            ("queue", json!({"actor": "rowan", "verb": "wait"})),
            ("say", json!({"to": "session", "text": "hi"})),
            ("commit", json!({"include_round": false})),
            ("release", json!({})),
        ];
        let gm_commands: Vec<&str> = COMMANDS
            .iter()
            .filter(|command| command.role == Role::Gm && command.id != "claim")
            .map(|command| command.id)
            .collect();
        let called: Vec<&str> = calls.iter().map(|(command, _)| *command).collect();
        assert_eq!(called, gm_commands);
        for (command, args) in calls {
            let args = args.as_object().cloned().unwrap_or_default();
            let ran = gm::run(&mut session, &Presence::default(), command, &args);
            assert!(!matches!(ran, Err(Reason::Schema)), "{command}");
        }
        assert!(matches!(
            gm::run(
                &mut session,
                &Presence::default(),
                "fly",
                &Default::default()
            ),
            Err(Reason::Schema)
        ));
    }

    /// Every GM command the hello lists has a tool description and schema. A command that is not
    /// a GM command has none.
    #[test]
    fn each_command_is_described() {
        for command in COMMANDS.iter().filter(|command| command.role == Role::Gm) {
            assert!(gm::describe(command.id).is_some(), "{}", command.id);
        }
        assert!(gm::describe("fly").is_none());
    }

    #[test]
    fn parsed_intent_reaches_the_session_with_verb_and_to() {
        let pack = copy_pack("docks", "gm_intent");
        let mut session = spookery_engine::peek(&pack).unwrap();
        let args = json!({"actor": "rowan", "verb": "wait", "to": ["wren"]});
        let call = crate::protocol::parse_args(args.as_object()).unwrap();
        let queued = session
            .queue_gm_intent(&Presence::default(), call, || Ok("i1".into()))
            .unwrap();
        let want = QueuedVerb {
            id: "i1".into(),
            actor_id: "rowan".into(),
            verb_id: "wait".into(),
        };
        assert_eq!(queued, want);
        let intent = &session.queued_intents()[0];
        assert_eq!(intent.verb_id, "wait");
        assert_eq!(intent.args.message_to, Some(vec!["wren".into()]));
    }
}
